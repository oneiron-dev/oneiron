//! The resident's own side of the vault's seats' door, and what the native parts are driven through: talk, the one
//! code-mode import a tool step makes, the live offers a pin is checked against, the step journal, what a model
//! send asks of a limit, and the files of this machine a lead reads. Every call is proved by the resident's key and
//! judged by the Gate; nothing here decides.

use super::{attempt, lead_files, speech};
use core_gate::call::words::KEPT_RECEIPT_MISSING;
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
use host_node::clock::native::{
    Begin, Delivery, LeaseMark, NativeState, NativeStep, Permission, Since, Steps,
};
use host_node::door::{self, OwnKey};
use pack_code_mode::forms::Execute;
use pack_code_mode::verbs::EXECUTE;
use pack_model_routing::forms::{
    AttemptAnswered, Bind, OffersAsked, OffersShownOnRoutes, SlotAnswer,
};
use pack_model_routing::job_offer::{AccountTime, Catalogue, LiveFacts, OfferFacts, PlanRefusal};
use pack_notes::forms::{ListArgs, NoteSeen};
use pack_talk::forms::{
    PostArgs, Posted, ReadRoomArgs, ReadTurnArgs, RoomPage, TurnRead, TurnSeen,
};
use pack_talk::verbs as talk;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often a held ask is looked at again. A look is two calls at a door that does one act at a time, and a model takes
/// seconds to answer.
const LOOK: Duration = Duration::from_millis(250);

/// How often a held ask is waited for anew: whether its order still runs.
const ASKED_AGAIN: Duration = Duration::from_secs(1);

/// Names the operator's file of what each lead reads of this machine's files: a list of [`LeadFiles`] as JSON.
const LEAD_FILES_VAR: &str = "ONEIRON_LEAD_FILES";

/// The words of the calls whose answer is only read: they may be asked again, and change nothing.
const READS: [Name; 3] = [
    pack_tasks::verbs::GET,
    pack_program::verbs::READ,
    pack_program::verbs::LANDING,
];

pub(super) const SEARCH: Name = Name::new("web.search");
pub(super) const FETCH: Name = Name::new("web.fetch");

/// The words of the calls that look at the web. A look may be asked again as a read may; but it leaves this machine, and
/// a search is paid, so it is proved as an effect is.
const LOOKS: [Name; 2] = [SEARCH, FETCH];

pub(crate) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_millis() as u64)
}

fn refused(why: &str) -> Refusal {
    Refusal::new(Name::new("native.stopped"), why)
}

/// Files of this machine that one lead may read at its place, by their paths in a folder, or in one commit of a tree.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LeadFiles {
    lead: Id,
    place: Place,
    alias: String,
    root: PathBuf,
    paths: Vec<String>,
    commit: Option<String>,
}

/// What the operator's file at `file` says, when nobody but this program's own user can write it.
fn lead_files_in(file: &Path) -> Result<Vec<lead_files::Binding>, String> {
    let own = fs::metadata("/proc/self").map_err(|e| e.to_string())?.uid();
    let folder = file.parent().filter(|_| file.is_absolute());
    let kept = folder.is_some_and(|folder| {
        [folder, file].into_iter().all(|at| {
            fs::symlink_metadata(at).is_ok_and(|kept| {
                !kept.is_symlink() && kept.uid() == own && kept.mode() & 0o022 == 0
            })
        })
    });
    if !kept {
        return Err("it is not a file its operator alone writes".into());
    }
    let text = fs::read(file).map_err(|e| e.to_string())?;
    let listed: Vec<LeadFiles> = serde_json::from_slice(&text).map_err(|e| e.to_string())?;
    Ok(listed
        .into_iter()
        .map(|one| lead_files::Binding {
            actor: one.lead,
            place: one.place,
            alias: one.alias,
            root: one.root,
            paths: one.paths,
            commit: one.commit,
        })
        .collect())
}

/// The serving host's ports of the native seats. That of the acts of a builder's program answers by the rules of the
/// builder's own tools ([`host_native_tools::next`]). That of the files a lead reads is filled also where the operator
/// names no file, or one that does not read: it then serves nobody, and such a read leaves this machine by no other port.
pub fn configure_ports(ports: &mut core_gate::Ports) {
    host_node::native_serving::install_acts(host_native_tools::next);
    let named = std::env::var_os(LEAD_FILES_VAR).map(PathBuf::from);
    let listed = named.map_or(Ok(vec![]), |file| {
        lead_files_in(&file).map_err(|why| format!("{}: {why}", file.display()))
    });
    let bindings = listed.unwrap_or_else(|why| {
        eprintln!("host.lead_files_invalid: {why}: no lead reads a file");
        vec![]
    });
    lead_files::install(ports, bindings);
}

/// Why a turn did not end whole.
#[derive(Clone, Debug)]
pub(crate) enum Stop {
    /// The permission ended: the clock keeps what ended it ([`Permission::ended`]).
    Permission,
    /// The Owner's word that the lead's wakes went on by is not the last one any more.
    Word,
    /// The last word on the wakes of one of the order's places changed since approval.
    Ordered,
    /// The order's unit ended, with its own word where it has one.
    Unit(Option<String>),
    Failed(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Stop::Failed(why)
    }
}

impl From<&str> for Stop {
    fn from(why: &str) -> Self {
        Stop::Failed(why.into())
    }
}

/// What one door read or proof saw before checking whether the permission crossed a hold.
pub(crate) enum Probe<T, E> {
    /// The door answered and the check stood.
    Done(T),
    /// No answer came from the door (silent or dropped path): not a vault refusal.
    Lost,
    /// The door answered and refused or showed that the condition no longer stands.
    Refused(E),
}

/// How [`prove_while_live`] waits through holds and detects whether a hold occurred during a probe.
pub(crate) trait HoldGate {
    type Mark: Copy;
    fn wait_live(&self) -> Option<Self::Mark>;
    fn since(&self, mark: Self::Mark) -> Since;
}

impl HoldGate for &Permission {
    type Mark = LeaseMark;

    fn wait_live(&self) -> Option<LeaseMark> {
        self.wait_live_mark()
    }

    fn since(&self, mark: LeaseMark) -> Since {
        Permission::since(self, mark)
    }
}

#[cfg(test)]
impl<F: Fn() -> bool> HoldGate for F {
    type Mark = ();

    fn wait_live(&self) -> Option<()> {
        self().then_some(())
    }

    fn since(&self, (): ()) -> Since {
        if self() { Since::Live } else { Since::Ended }
    }
}

/// A mark spans the *whole* probe. Even a hold that has already ended invalidates its
/// answer. A positive refusal (including a stop) is not a dropped connection.
pub(crate) fn prove_while_live<T, E, G: HoldGate>(
    gate: G,
    mut probe: impl FnMut() -> Probe<T, E>,
    ended: impl Fn() -> E,
) -> Result<(T, G::Mark), E> {
    loop {
        let mark = gate.wait_live().ok_or_else(&ended)?;
        match (probe(), gate.since(mark)) {
            (_, Since::Ended) => return Err(ended()),
            (Probe::Refused(err), _) => return Err(err),
            (Probe::Done(value), Since::Live) => return Ok((value, mark)),
            (Probe::Lost, Since::Live) => {
                // The path can close just before the lease expires. Don't spin on a silent door.
                std::thread::sleep(LOOK);
            }
            (_, Since::Held) => {
                #[cfg(test)]
                observe(Point::Held);
            }
        }
    }
}

/// The integration laboratory can block at a boundary, but never supply a decision.
#[cfg(test)]
pub(crate) enum Point<'a> {
    Prompt,
    Opening,
    Program,
    Before(&'a str),
    After(&'a str, Begin),
    Held,
    Failed(&'a str),
}

#[cfg(test)]
type Observer = Box<dyn FnMut(Point<'_>)>;

#[cfg(test)]
thread_local! {
    pub(crate) static OBSERVER: std::cell::RefCell<Option<Observer>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(test)]
pub(crate) fn observe(point: Point<'_>) {
    OBSERVER.with_borrow_mut(|observer| {
        if let Some(notify) = observer {
            notify(point);
        }
    });
}

/// What a single read call at the door came to: answered and decoded (`Done`), refused or
/// unreadable (`Refused`), or no answer came from the door (`Lost`).
pub(crate) enum ReadOutcome<T> {
    Done(T),
    Refused,
    Lost,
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
        let args = json!({ "args_raw": hex::encode(args) });
        self.told(place, verb, args, name, &mut Value::Null)
    }

    /// The same in the door's JSON: with the verb's arguments as it writes them, and a done call's output.
    pub(crate) fn call_in_json(
        &self,
        place: Place,
        verb: &Name,
        args: &Value,
        name: &str,
    ) -> (Told, Value) {
        let mut output = Value::Null;
        let told = self.told(place, verb, json!({ "args": args }), name, &mut output);
        (told, output)
    }

    fn told(
        &self,
        place: Place,
        verb: &Name,
        mut params: Value,
        name: &str,
        shown: &mut Value,
    ) -> Told {
        params["verb"] = json!(verb.as_str());
        params["place"] = json!(place);
        params["call"] = json!(name);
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
                *shown = result["output"].take();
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

    pub(crate) fn try_read<T: DeserializeOwned>(
        &self,
        place: Place,
        verb: &Name,
        args: &impl serde::Serialize,
    ) -> ReadOutcome<T> {
        let Ok(args) = postcard::to_allocvec(args) else {
            return ReadOutcome::Refused;
        };
        let Told::Answered(answer, _) = self.call(place, verb, &args, &door::fresh_name()) else {
            return ReadOutcome::Lost;
        };
        let CallAnswer::Done { output, .. } = *answer else {
            return ReadOutcome::Refused;
        };
        postcard::from_bytes(&output).map_or(ReadOutcome::Refused, ReadOutcome::Done)
    }

    pub(crate) fn read<T: DeserializeOwned>(
        &self,
        place: Place,
        verb: &Name,
        args: &impl serde::Serialize,
    ) -> Option<T> {
        match self.try_read(place, verb, args) {
            ReadOutcome::Done(value) => Some(value),
            ReadOutcome::Refused | ReadOutcome::Lost => None,
        }
    }

    /// Whether the note `word` is the last word on the wakes of `place`, distinguishing a silent
    /// door (`Lost`) from a vault answer (`Done`) or refusal (`Refused`).
    pub(crate) fn try_is_last_word(&self, place: Place, word: Id) -> ReadOutcome<bool> {
        match self.try_last_word(place) {
            ReadOutcome::Done(last) => ReadOutcome::Done(last == Some(word)),
            ReadOutcome::Refused => ReadOutcome::Refused,
            ReadOutcome::Lost => ReadOutcome::Lost,
        }
    }

    /// Whether the note `word` is the last word on the wakes of `place`. `None`: the vault did not say.
    pub(crate) fn is_last_word(&self, place: Place, word: Id) -> Option<bool> {
        match self.try_is_last_word(place, word) {
            ReadOutcome::Done(same) => Some(same),
            ReadOutcome::Refused | ReadOutcome::Lost => None,
        }
    }

    /// The last word on the wakes of `place`, distinguishing a silent door (`Lost`) from a vault
    /// answer (`Done`) or refusal (`Refused`).
    pub(crate) fn try_last_word(&self, place: Place) -> ReadOutcome<Option<Id>> {
        let last = ListArgs {
            tag: Some("wake-pause".into()),
            count: Some(1),
            ..Default::default()
        };
        match self.try_read::<Vec<NoteSeen>>(place, &pack_notes::verbs::LIST, &last) {
            ReadOutcome::Done(seen) => ReadOutcome::Done(seen.first().map(|note| note.note)),
            ReadOutcome::Refused => ReadOutcome::Refused,
            ReadOutcome::Lost => ReadOutcome::Lost,
        }
    }

    /// The offers of `role` this resident is shown now, distinguishing a silent door (`Lost`) from
    /// a vault refusal (`Refused`).
    pub(crate) fn try_offers(
        &self,
        place: Place,
        role: &str,
        difficulty: &str,
        need: &str,
        max_ms: u64,
    ) -> Probe<Offers, String> {
        let unshown = |why: &str| format!("the live offers were not shown: {why}");
        let Ok(proofs) = door::fresh_proofs_as(&self.at, &self.key, 3) else {
            return Probe::Lost;
        };
        let calls: Vec<Value> = proofs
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
        let Ok(reply) = door::ask_raw(&self.at, "detached_facts", &params.to_string()) else {
            return Probe::Lost;
        };
        match Offers::read(&reply["result"]) {
            Some(offers) => Probe::Done(offers),
            None => {
                let told = &reply["result"];
                let said = [&reply["error"]["message"], &told["word"], &told["status"]];
                let mut said = said.iter().filter_map(|word| word.as_str());
                Probe::Refused(unshown(said.find(|word| !word.is_empty()).unwrap_or("-")))
            }
        }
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

    /// The first of them in the Owner's order that serves `model`: its name, its provider and the account it is paid
    /// from.
    pub(crate) fn first_of(&self, model: &str) -> Option<(&str, &str, &str)> {
        let able = &self.shown.offers.able;
        let offer = able.iter().find(|offer| offer.model == model)?;
        let facts = self.facts.offers.get(&offer.offer)?;
        Some((&offer.offer, &offer.provider, &facts.account))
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
    /// Why nothing of the post stands in the vault. `None`: it does, or nobody can tell.
    pub unsaid: Option<String>,
    /// Set when a read call received no answer from the door (`Told::Lost`), not a vault answer.
    pub lost: bool,
}

impl<'a> Speaker<'a> {
    pub(crate) fn new(seats: &'a Seats, name: String) -> Self {
        Self {
            seats,
            name,
            posted: None,
            unsaid: Some("the turn is not open as its own any more".into()),
            lost: false,
        }
    }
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
        let read: TurnRead = match self.seats.try_read(place, &talk::READ_TURN, &args) {
            ReadOutcome::Done(read) => read,
            ReadOutcome::Lost => {
                self.lost = true;
                return None;
            }
            ReadOutcome::Refused => return None,
        };
        let room: RoomPage = match self.seats.try_read(place, &talk::READ_ROOM, &page) {
            ReadOutcome::Done(room) => room,
            ReadOutcome::Lost => {
                self.lost = true;
                return None;
            }
            ReadOutcome::Refused => return None,
        };
        Some((read.turn?, room.head))
    }

    fn post(&mut self, call: CallId, place: Place, args: PostArgs) -> Option<Posted> {
        (call == CallId::of(&[self.name.as_bytes()])).then_some(())?;
        let args = postcard::to_allocvec(&args).ok()?;
        self.unsaid = None;
        let Told::Answered(answer, _) = self.seats.call(place, &talk::TURN_POST, &args, &self.name)
        else {
            return None;
        };
        let (output, receipt) = match *answer {
            CallAnswer::Done { output, receipt } => (output, receipt),
            CallAnswer::Refused { refusal, .. } => {
                self.unsaid = Some(format!("{}: {}", refusal.word.as_str(), refusal.why));
                return None;
            }
            CallAnswer::Held { held, .. } => {
                self.unsaid = Some(format!("the post waits for a yes: {}", held.0.to_hex()));
                return None;
            }
        };
        (receipt.call == call).then_some(())?;
        self.posted = Some(receipt);
        postcard::from_bytes(&output).ok()
    }
}

/// Outcome of writing a step's intent to the turn's journal.
pub(crate) enum Begun {
    Step(NativeStep),
    Held,
    Ended,
    Refused,
}

/// What every step of `turn` says alike in the clock's journal under `policy`.
pub(crate) fn about(delivery: &Delivery, turn: &str, policy: &Value) -> NativeStep {
    NativeStep {
        vault: delivery.binding.vault.clone(),
        resident: delivery.binding.builder.clone(),
        session: delivery.session.clone(),
        turn: Some(turn.into()),
        order: None,
        attempt: None,
        ordinal: 0,
        operation: String::new(),
        tool: None,
        input: [0; 32],
        policy: file_hash(policy.to_string().as_bytes()),
        call: String::new(),
        after: None,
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
    last_mark: Option<LeaseMark>,
}

impl Journal {
    pub(crate) fn new(steps: Steps, about: NativeStep) -> Self {
        Self {
            steps,
            about,
            ordinal: 0,
            after: None,
            reads: 0,
            last_mark: None,
        }
    }

    /// The number the next step takes.
    pub(crate) fn next(&self) -> u64 {
        self.ordinal + 1
    }

    /// The word of the next read, or of the next look: either may be asked again, so each is numbered.
    pub(crate) fn next_read(&mut self) -> String {
        self.reads += 1;
        format!("read.{}", self.reads)
    }

    /// A read may share the previous step's proof only until the first intervening hold.
    pub(crate) fn current_mark(&self, permission: &Permission) -> Option<LeaseMark> {
        self.last_mark
            .filter(|mark| permission.since(*mark) == Since::Live)
    }

    /// Writes the intent of one step only if the permission stayed continuously live in `mark`,
    /// returning the bridge's exact decision without a second read of the permission.
    pub(crate) fn begin_in(
        &mut self,
        operation: &str,
        tool: Option<&Name>,
        input: &[u8],
        call: &str,
        mark: LeaseMark,
    ) -> Begun {
        let step = NativeStep {
            ordinal: self.next(),
            operation: operation.into(),
            tool: tool.map(|tool| tool.as_str().into()),
            input: file_hash(input),
            call: call.into(),
            after: self.after.clone(),
            ..self.about.clone()
        };
        #[cfg(test)]
        observe(Point::Before(operation));
        let answer = self.steps.try_begin_in(&step, mark);
        #[cfg(test)]
        observe(Point::After(operation, answer));
        match answer {
            Begin::Begun => {
                self.ordinal += 1;
                self.last_mark = Some(mark);
                Begun::Step(step)
            }
            Begin::Held => Begun::Held,
            Begin::Ended => Begun::Ended,
            Begin::Refused => Begun::Refused,
        }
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

/// A proof may outwait the lease in which it was requested. Only the returned mark admits the step.
pub(crate) trait StepProof {
    fn prove(&mut self, mark: LeaseMark) -> Result<LeaseMark, Stop>;
}

/// CallerPort and program::run can carry only a Refusal. A failed proof retires the
/// callback itself, so even a caller that handles a refusal cannot prove again.
enum Authority<F> {
    Ready(F),
    Stopped(Stop),
}

impl<F: FnMut() -> Result<LeaseMark, Stop>> StepProof for Authority<F> {
    fn prove(&mut self, _: LeaseMark) -> Result<LeaseMark, Stop> {
        match self {
            Self::Ready(prove) => prove().inspect_err(|stop| *self = Self::Stopped(stop.clone())),
            Self::Stopped(stop) => Err(stop.clone()),
        }
    }
}

// The standalone program laboratories supply a one-shot resident check. It cannot
// renew a lease: the journal must still accept the mark from before the check.
#[cfg(test)]
impl<F: FnMut() -> bool> StepProof for F {
    fn prove(&mut self, mark: LeaseMark) -> Result<LeaseMark, Stop> {
        self().then_some(mark).ok_or(Stop::Permission)
    }
}

/// The seat's code mode: each program is one step of the journal. One of a harness act makes the one import it names; a
/// resident's own ([`Hands::run`]) calls whatever it was handed.
pub(crate) struct Hands<'a> {
    pub seats: &'a Seats,
    pub journal: &'a mut Journal,
    pub permission: &'a Permission,
    /// Actor, version, try, route and brief, proved again before an effect.
    pub proved: &'a mut dyn StepProof,
}

impl CallerPort for Hands<'_> {
    fn call_verb(&mut self, name: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        let program: Execute = pack_code_mode::forms::read(&args)
            .ok_or_else(|| refused("the tool's program does not read"))?;
        let ([import], true) = (&program.imports[..], name == EXECUTE) else {
            return Err(refused("a tool step is one program with one import"));
        };
        let reads = READS.contains(import);
        // An effect is one step under one name; a read or a look may be asked again.
        let operation = if reads || LOOKS.contains(import) {
            self.journal.next_read()
        } else {
            "tool".to_string()
        };
        self.made(
            !reads,
            &operation,
            import,
            place,
            &args,
            "the turn's permission ended before the effect",
        )
    }

    fn now(&self) -> Moment {
        Moment(unix_ms())
    }
}

impl Hands<'_> {
    /// Run one act through the refusal-only port. Return a proof's exact stop before
    /// interpreting the act's answer or checking the permission again.
    pub(crate) fn with<T>(
        seats: &Seats,
        journal: &mut Journal,
        permission: &Permission,
        proved: impl FnMut() -> Result<LeaseMark, Stop>,
        act: impl FnOnce(&mut Hands<'_>) -> T,
    ) -> Result<T, Stop> {
        let mut authority = Authority::Ready(proved);
        let answer = act(&mut Hands {
            seats,
            journal,
            permission,
            proved: &mut authority,
        });
        match authority {
            Authority::Ready(_) => Ok(answer),
            Authority::Stopped(stop) => Err(stop),
        }
    }

    /// Runs a resident's own program: one effect under the word `program`, be it handed many verbs, one or none.
    pub(crate) fn run(&mut self, place: Place, program: &Execute) -> Result<Vec<u8>, Refusal> {
        let args = pack_code_mode::forms::encode(program);
        self.made(
            true,
            "program",
            &EXECUTE,
            place,
            &args,
            "the turn's permission ended before the program",
        )
    }

    /// An effect always proves; even a read proves again after a hold. The bridge
    /// admits the step only in the continuous lease of that proof.
    fn begin_step(
        &mut self,
        prove: bool,
        operation: &str,
        tool: &Name,
        args: &[u8],
    ) -> Result<(NativeStep, String), Stop> {
        loop {
            let mut mark = self.permission.wait_live_mark().ok_or(Stop::Permission)?;
            if prove || self.journal.last_mark != Some(mark) {
                mark = self.proved.prove(mark)?;
            }
            let call = format!(
                "native/{}/{}",
                self.journal.about.session,
                self.journal.next()
            );
            match self
                .journal
                .begin_in(operation, Some(tool), args, &call, mark)
            {
                Begun::Step(step) => return Ok((step, call)),
                Begun::Held => continue,
                Begun::Ended => return Err(Stop::Permission),
                Begun::Refused => return Err("the step is not this turn's to make".into()),
            }
        }
    }

    /// Makes one call of code mode as the journal's next step: its intent before it, and what became of it after.
    fn made(
        &mut self,
        prove: bool,
        operation: &str,
        tool: &Name,
        place: Place,
        args: &[u8],
        why_ended: &str,
    ) -> Result<Vec<u8>, Refusal> {
        let (step, call) =
            self.begin_step(prove, operation, tool, args)
                .map_err(|stop| match stop {
                    Stop::Failed(why) => refused(&why),
                    _ => refused(why_ended),
                })?;
        let Told::Answered(answer, _) = self.seats.call(place, &EXECUTE, args, &call) else {
            // Its step stays open: whoever comes next finds an effect nobody can tell of, and repeats nothing.
            return Err(refused("no answer came for the step"));
        };
        let (kept, told) = match *answer {
            CallAnswer::Done { output, receipt } => (
                self.journal.applied(&step, &receipt.id.0.to_hex()),
                Ok(output),
            ),
            CallAnswer::Refused { refusal, .. } if refusal.word == KEPT_RECEIPT_MISSING => {
                // The call was kept, but its outcome is unknown. Leave its intent open.
                return Err(refusal);
            }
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

/// Says that the attempt holds the answer of the ask `name`, which its serving host keeps until then: one look of it
/// more, with `taken` beside the call. A thread of its own says it, under the turn's key opened once more: the turn
/// goes on meanwhile, and a word that is lost costs that host's memory alone.
fn says_taken(delivery: &Delivery, builder: Id, place: Place, name: String, args: &[u8]) {
    let binding = delivery.binding.clone();
    let look = json!({ "args_raw": hex::encode(args), "taken": true });
    let says = move || {
        let Ok(key) = OwnKey::open(&binding.key) else {
            return;
        };
        let at = binding.seats.clone();
        let verb = pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT;
        Seats { at, key, builder }.told(place, &verb, look, &name, &mut Value::Null);
    };
    let _ = std::thread::Builder::new().spawn(says);
}

/// Asks the pinned model once and waits for that ask alone, under its first name and bytes, while the delivery's
/// permission lives and the order `runs`. A model of this machine's own answers at once.
pub(crate) fn ask<'a>(
    seats: &Seats,
    place: Place,
    asking: impl Into<attempt::Asking<'a>>,
    step: &attempt::Step,
    delivery: &Delivery,
    runs: &dyn Fn() -> bool,
) -> Asked {
    let asking = asking.into();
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
    let at_once = attempt::drive(
        &mut state,
        asking,
        step,
        |call, verb, bytes| tell(call, verb, bytes, &mut kept, &mut told),
        attempt::Evidence::Waiting,
    );
    if let Some(delivered) = at_once {
        return Asked::Answered(Box::new(delivered));
    }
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
        // An ask already in flight waits through a hold; only an ended permission or a stop cuts it short.
        if delivery.permission.is_ended() || (due && !runs()) {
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
            // This look is the attempt's own wait seen again. Asking once more to say so could be told that the act
            // ended, and an attempt that is told so while it waits is closed.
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
                let failed = output.as_ref().and_then(|output| match &output.answer {
                    SlotAnswer::Failed(failure) => {
                        Some(format!("{:?}: {}", failure.class, failure.detail))
                    }
                    SlotAnswer::Served { .. } => None,
                });
                let evidence = attempt::Evidence::End(made, output);
                let delivered = attempt::drive(
                    &mut state,
                    asking,
                    step,
                    |call, verb, bytes| tell(call, verb, bytes, &mut kept, &mut told),
                    evidence,
                );
                let Some(delivered) = delivered else {
                    return Asked::Failed(failed.unwrap_or_else(|| why(&seen)));
                };
                says_taken(delivery, seats.builder, place, name, &args);
                return Asked::Answered(Box::new(delivered));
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use host_node::clock::native::Outcome;
    use proofs_host::between::{Between, Silence};
    use proofs_host::native::delivered;
    use proofs_host::program::{in_a_home_of_its_own, read, text, wait_for};
    use proofs_host::seats::native_lead::{LEAD_READS, NativeLead};

    #[test]
    fn hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal() {
        use core_gate::call::words::SKIPPED_BY_HOOK;
        use proofs_host::native::{StandInDoor, any_challenge};

        in_a_home_of_its_own(
            module_path!(),
            "hands_made_leaves_step_unresolved_on_kept_receipt_missing_and_applies_definite_refusal",
            |_| {
                let lead = NativeLead::open(&[LEAD_READS]);
                let turn = lead.is_asked("When is high water?");
                let profile = lead.profile_at(&lead.home.seats, json!({}));
                delivered(&profile, |wake| {
                    let step = about(&wake, text(&turn), &Value::Null);
                    let mut journal = Journal::new(wake.steps.clone(), step);
                    let place = wake.binding.place;
                    for word in [SKIPPED_BY_HOOK, KEPT_RECEIPT_MISSING] {
                        let error = json!({"error": {"data": {"word": word.as_str()}}});
                        let door = StandInDoor::new(move |method, _| match method {
                            "beat" => json!({"result": {}}),
                            "challenge" => json!({"result": any_challenge()}),
                            "call" => error.clone(),
                            _ => Value::Null,
                        });
                        let seats = Seats {
                            at: door.door.clone(),
                            key: lead.team.lead.key(),
                            builder: read(&lead.team.lead.id),
                        };
                        let mut hands = Hands {
                            seats: &seats,
                            journal: &mut journal,
                            permission: &wake.permission,
                            proved: &mut || true,
                        };
                        let args = word.as_str().as_bytes();
                        let made = hands.made(true, "program", &EXECUTE, place, args, "ended");
                        assert_eq!(made.unwrap_err().word, word);
                    }
                    let steps = wake.steps.fold().unwrap();
                    assert!(matches!(
                        steps.as_slice(),
                        [(_, Some(NativeState::Applied { effect, .. })), (_, None)]
                            if effect == "refused:gate.skipped_by_hook"
                    ));
                    (Outcome::Unknown, ())
                });
            },
        );
    }

    #[test]
    fn begin_step_returns_stop_immediately_when_proof_fails_after_hold() {
        in_a_home_of_its_own(
            module_path!(),
            "begin_step_returns_stop_immediately_when_proof_fails_after_hold",
            |_| {
                let lead = NativeLead::open(&[LEAD_READS]);
                let turn = lead.is_asked("When is high water?");
                let silence = Silence::default();
                let door = silence.clone();
                let gate = Between::gating(
                    &lead.home.seats,
                    move |_| {
                        door.waits();
                        true
                    },
                    |_, answer| Some(answer),
                );
                let profile = lead.profile_at(&gate.door, json!({}));
                delivered(&profile, |wake| {
                    let seats = Seats {
                        at: gate.door.clone(),
                        key: lead.team.lead.key(),
                        builder: read(&lead.team.lead.id),
                    };
                    let step = about(&wake, text(&turn), &Value::Null);
                    let mut journal = Journal::new(wake.steps.clone(), step);
                    let permission = &wake.permission;
                    for fails in [true, false] {
                        let before = permission.wait_live_mark().unwrap();
                        let mut returned = None;
                        let mut proved = Authority::Ready(|| {
                            assert!(returned.is_none(), "repeated a successful proof");
                            silence.holds();
                            wait_for("a held lease", || permission.is_held().then_some(()));
                            assert_eq!(permission.since(before), Since::Held);
                            if fails {
                                return Err(Stop::Unit(Some("cancelled".into())));
                            }
                            silence.lets_go();
                            let after = permission.wait_live_mark().unwrap();
                            assert_ne!(before, after);
                            returned = Some(after);
                            Ok(after)
                        });
                        let mut hands = Hands {
                            seats: &seats,
                            journal: &mut journal,
                            permission,
                            proved: &mut proved,
                        };
                        let begun = hands.begin_step(true, "program", &EXECUTE, b"");
                        if fails {
                            assert!(
                                matches!(begun, Err(Stop::Unit(Some(word))) if word == "cancelled")
                            );
                            assert!(permission.is_held());
                            assert!(wake.steps.fold().unwrap().is_empty());
                            silence.lets_go();
                        } else {
                            let (step, _) = begun.unwrap();
                            assert_eq!(step.ordinal, 1);
                            assert_eq!(journal.last_mark, returned);
                        }
                    }
                    // Only the intent was written; no effect was attempted.
                    (Outcome::Unknown, ())
                });
            },
        );
    }
}
