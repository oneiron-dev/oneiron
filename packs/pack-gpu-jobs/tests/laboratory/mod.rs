//! A fleet for the tests of the GPU jobs pack and of the base host: machines, cards and boxes kept in memory by one
//! stand-in pack that fills the pack's ports, one vault or two paired ones, and an order from placed to finished.
//! No loop runs by itself on the two machines ([`Rig`]): a test calls each pass.
#![allow(dead_code)]

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{KeyDecl, SettingPlace, Value};
use core_pack_api::gate_facts::{self, HomeIdentityAnswer, HomeIdentityRequest};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Change, Draft, KindDecl, Op, Row, RowKey, Shape, Stamp as RowStamp,
    View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, SettingOrigin,
    SigningAct, Undo, VerbDecl, Version,
};
use core_store::{Store, WriteHandle};
use pack_gpu_jobs::decider::PLACE_WAIT;
use pack_gpu_jobs::fleet::admission::{
    AdmissionRecord, EffectiveMarks, Generation, MarkOrigins, PolicyObservation, VerifiedMark,
};
use pack_gpu_jobs::fleet::boxes::{COOLDOWN, Cooldown, Refused};
use pack_gpu_jobs::fleet::cache::{self, Root, Stage, Tree};
use pack_gpu_jobs::fleet::disk::{BOUND, SCRATCH};
use pack_gpu_jobs::fleet::history::{
    HISTORY, HistoryAsk, HistoryOf, HistoryPage, HistoryWhat, NOTE, RunSeen,
};
use pack_gpu_jobs::fleet::measured::{Reported, Sampled};
use pack_gpu_jobs::fleet::snapshot::{
    Capacity, Disk, Load, Mount, Reading, Sample, Snapshot, Stamp, State,
};
use pack_gpu_jobs::fleet::{self, ADMISSION, HEAD, REPORT};
use pack_gpu_jobs::forms::all_in::{self, Ask, Offer, Up};
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{
    PACK, body, declaration, jobs, keys, kinds, ports, scope_bounds, verbs, words,
};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

pub const STAND_IN: Name = Name::new("stand-in");
/// The stand-in's one row for each box: its own act may hand something on only at a place where it read a row.
const BOX: Name = Name::new("stand-in.box");
/// What a box costs a second at the stand-in's price.
pub const RATE: u64 = 3;

pub fn id(tag: &str) -> Id {
    Id::of(Purpose::new("gpu.test_runs"), &[tag.as_bytes()])
}

/// The place both loops are called at: it holds every other place of a test.
pub fn world() -> Place {
    Place::whole_world(id("world"))
}

/// One part of that world: who is let in there is shown nothing of another.
pub fn facet(tag: &str) -> Place {
    let facet = Axis::One(id(tag));
    Place { facet, ..world() }
}

pub fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

pub fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..ActInput::default()
    }
}

pub fn set_vault(vault: &mut Vault, key: Name, value: Value) {
    vault.put_setting(key, value);
}

pub fn end(cause: Name, exit: Option<i32>, occupied_ms: u64) -> End {
    End {
        cause,
        occupied_ms,
        exit,
        checkpoint: None,
    }
}

// ---- the stand-in pack: the machines' scopes, the provider of boxes and the decider ----

/// What the machines and the provider know, by machine and key. A test writes it as the world outside would.
#[derive(Clone, Default)]
pub struct Scope(Arc<Mutex<Known>>);

#[derive(Default)]
pub struct Known {
    /// The machine that serves when a person or the pack calls the pass.
    pub home: Option<Id>,
    /// What each machine says of itself; the runs come on top of it.
    pub facts: BTreeMap<Id, ScopeFacts>,
    pub runs: BTreeMap<(Id, Id), ScopeState>,
    pub payloads: BTreeMap<(Id, String), Vec<u8>>,
    /// What a run has written so far, told of it while it runs ([`Scope::writes`]).
    pub so_far: BTreeMap<Id, Vec<ScopeOutput>>,
    /// The ports' entries that are refused now, by their last word.
    pub refuses: BTreeSet<&'static str>,
    /// The machines list no running key, though they know it when they are asked for it.
    pub quiet: bool,
    /// Every launch, stop and signal: the entry, the machine and the key.
    pub asked: Vec<(String, Id, Id)>,
    /// Every launch as it was asked.
    pub launches: Vec<ScopeLaunch>,
    /// The machine the decider picks for an order, whatever it is offered.
    pub picks: Option<Id>,
    /// What it picks at its next questions, of whatever slot. After them `picks` holds, and else the rule's own pick.
    pub slot_picks: VecDeque<String>,
    /// Every question it was asked, whole.
    pub slot_asks: Vec<SlotAsk>,
    /// What it was offered each time, without the wait: a dry pick (`PickSeen`) names machines alone.
    pub options: Vec<Vec<String>>,
    pub boxes: BTreeMap<Id, Rented>,
    /// What the provider's sweep shows, handed on at its next own act.
    pub sweep: Option<RentReport>,
    /// The words the host of the next launch fails to make its unit with ([`Scope::fails_to_arm`]).
    pub fails_to_arm: Option<String>,
    /// The host of the next launch cannot tell whether it started the unit
    /// ([`Scope::cannot_tell_the_next_launch`]).
    pub cannot_tell: bool,
    /// What the host said of each unit it failed to make, by machine and key: a look-up tells it after the state.
    pub said: BTreeMap<(Id, Id), String>,
}

/// One box as its provider knows it.
pub struct Rented {
    pub up: RentUp,
    place: Place,
    /// What a look-up tells, with the term of the box where the provider has one.
    pub state: RentState,
    pub term: Option<(bool, u64, Moment)>,
    /// What the core told of the create, handed on once; `None`: nothing yet.
    pub told: Option<UpTold>,
    pub downs: Vec<RentDown>,
    /// The next answers to a request to take the box down; after them it goes.
    pub down_answers: VecDeque<RentState>,
}

/// The machine as it stands: room for everything and no card.
pub fn facts(machine: Id) -> ScopeFacts {
    ScopeFacts {
        machine,
        scopes: vec![STAND_IN],
        bounds: [REQUIRE_DEFAULT, scope_bounds::MINIMUM_CONTRACT].concat(),
        tools: Vec::new(),
        warm: Vec::new(),
        devices: Vec::new(),
        threads_total: 16,
        threads_free: 16,
        memory_total_mib: 64_000,
        memory_free_mib: 64_000,
        disk_free_mib: 100_000,
        running: Vec::new(),
        ended: Vec::new(),
        ready: true,
        drained_since: None,
    }
}

pub fn card(name: &str, held_by: Option<Id>) -> DeviceFacts {
    DeviceFacts {
        id: name.into(),
        kind: Name::new("gpu"),
        memory_mib: 24_000,
        features: Vec::new(),
        held_by,
        busy_until: None,
    }
}

impl Scope {
    pub fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap()
    }

    /// Changes what a machine says of itself.
    pub fn tell(&self, machine: Id, change: impl FnOnce(&mut ScopeFacts)) {
        let mut known = self.known();
        change(known.facts.entry(machine).or_insert_with(|| facts(machine)));
    }

    /// The host of the next launch fails to make its unit and says `words`, as the base host's scope hands a launch to
    /// it: the launch is not known yet, and the look-up tells the end at no length, `gpu.never_started`, and the words.
    pub fn fails_to_arm(&self, words: &str) {
        self.known().fails_to_arm = Some(words.to_string());
    }

    /// The host of the next launch cannot say whether it started the unit: the launch is not known yet, and the
    /// look-up cannot tell until the test says what runs.
    pub fn cannot_tell_the_next_launch(&self) {
        self.known().cannot_tell = true;
    }

    /// The run under `key` ends so; its machine's next pass reads it.
    pub fn end(&self, machine: Id, key: Id, cause: Name, exit: Option<i32>, occupied_ms: u64) {
        self.ended(machine, key, end(cause, exit, occupied_ms), &[]);
    }

    /// The same with the files the run left.
    pub fn ended(
        &self,
        machine: Id,
        key: Id,
        end: End,
        files: &[(&str, &[u8])],
    ) -> Vec<ScopeOutput> {
        let mut known = self.known();
        let outputs = files.iter().map(|(name, data)| stated(name, data));
        let outputs: Vec<ScopeOutput> = outputs.collect();
        for (name, data) in files {
            let payload = (key, name.to_string());
            known.payloads.insert(payload, data.to_vec());
        }
        let state = ScopeState::Ended {
            end,
            outputs: outputs.clone(),
        };
        known.runs.insert((machine, key), state);
        outputs
    }

    /// A file of the run under `key` as it stands now. Its machine tells of it while the run goes on.
    pub fn writes(&self, key: Id, name: &str, data: &[u8]) {
        let mut known = self.known();
        let files = known.so_far.entry(key).or_default();
        files.retain(|file| file.name != name);
        files.push(stated(name, data));
        known.payloads.insert((key, name.into()), data.to_vec());
    }

    /// The keys an entry was asked for on a machine.
    pub fn asked(&self, entry: &str, machine: Id) -> Vec<Id> {
        let known = self.known();
        let asked = known.asked.iter();
        let asked = asked.filter(|(op, on, _)| op == entry && *on == machine);
        asked.map(|(_, _, key)| *key).collect()
    }

    /// The declaration and the body of the pack that answers from it: `rents` adds the provider's own job, and the
    /// entry `asks` waits for the Owner's yes.
    pub fn pack(&self, rents: bool, asks: Option<&str>) -> (Declaration, StandIn) {
        self.pack_with_launch_host(rents, asks, true)
    }

    /// Same as [`Self::pack`], with explicit control over whether `stand-in.launch` declares the
    /// outside `(linux-scope.host, linux-scope.host.launch)` port call.
    pub fn pack_with_launch_host(
        &self,
        rents: bool,
        asks: Option<&str>,
        launch_host: bool,
    ) -> (Declaration, StandIn) {
        let entry = |op: &str| Name::parse(&format!("{STAND_IN}.{op}")).unwrap();
        let rows = entry("rows");
        let mut d = Declaration::new(STAND_IN, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(BOX, BOX, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: rows.clone(),
            guarded: false,
        }];
        let reads = [
            (
                "describe",
                ports::SCOPE,
                ports::SCOPE_DESCRIBE,
                form::NOTHING,
                form::SCOPE_FACTS,
            ),
            (
                "look_up",
                ports::SCOPE,
                ports::SCOPE_LOOK_UP,
                form::SCOPE_KEY,
                form::SCOPE_STATE,
            ),
            (
                "output",
                ports::SCOPE,
                ports::SCOPE_OUTPUT,
                form::SCOPE_OUTPUT_ASK,
                form::SCOPE_OUTPUT_BYTES,
            ),
            (
                "choose",
                ports::DECIDE,
                ports::DECIDE_CHOOSE,
                form::SLOT_ASK,
                form::SLOT_ANSWER,
            ),
            (
                "quote",
                ports::RENT,
                ports::RENT_QUOTE,
                form::RENT_QUOTE_ASK,
                form::RENT_TERMS,
            ),
            (
                "box",
                ports::RENT,
                ports::RENT_LOOK_UP,
                form::RENT_LOOK_UP,
                form::RENT_STATE,
            ),
        ];
        let writes = [
            (
                "launch",
                ports::SCOPE,
                ports::SCOPE_LAUNCH,
                form::SCOPE_LAUNCH,
                form::SCOPE_STATE,
            ),
            (
                "stop",
                ports::SCOPE,
                ports::SCOPE_STOP,
                form::SCOPE_KEY,
                form::SCOPE_STATE,
            ),
            (
                "signal",
                ports::SCOPE,
                ports::SCOPE_SIGNAL,
                form::SCOPE_SIGNAL,
                form::SCOPE_STATE,
            ),
            (
                "forget",
                ports::SCOPE,
                ports::SCOPE_FORGET,
                form::SCOPE_KEY,
                form::SCOPE_STATE,
            ),
            (
                "up",
                ports::RENT,
                ports::RENT_UP,
                form::RENT_UP,
                form::RENT_STATE,
            ),
            (
                "down",
                ports::RENT,
                ports::RENT_DOWN,
                form::RENT_DOWN,
                form::RENT_STATE,
            ),
        ];
        let effects = std::slice::from_ref(&rows);
        for (op, port, operation, ask, told) in reads {
            let read = VerbDecl::read(entry(op), ask, told);
            d.verbs.push(read.filling(port, operation));
        }
        for (op, port, operation, ask, told) in writes {
            let (class, undo) = match asks == Some(op) {
                true => (DELETE_ITEMS, Undo::OneWay),
                false => (REVERSIBLE_WORK, Undo::Unstated),
            };
            let mut write = VerbDecl::write(entry(op), ask, told, class, undo, effects)
                .filling(port, operation);
            if launch_host && op == "launch" {
                write = write.calling(
                    Name::new("linux-scope.host"),
                    Name::new("linux-scope.host.launch"),
                );
            }
            d.verbs.push(write);
        }
        if rents {
            let (tell, nothing) = (entry("tell"), form::NOTHING);
            let undo = Undo::Unstated;
            let write = VerbDecl::write(
                tell.clone(),
                nothing.clone(),
                nothing,
                REVERSIBLE_WORK,
                undo,
                effects,
            );
            let write = write.calling(ports::RENT, ports::RENT_UP_TOLD);
            d.verbs.push(write.calling(ports::RENT, ports::RENT_REPORT));
            let every = When::Every { period_ms: 30_000 };
            let job = JobDecl::new(tell.clone(), every).may_be_taken_again();
            d.jobs = vec![job.under_power(tell)];
        }
        d.ports_filled = vec![ports::SCOPE, ports::DECIDE, ports::RENT];
        d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
        let pack = StandIn(d.clone(), self.clone());
        (d, pack)
    }

    fn answer(
        &self,
        op: &str,
        machine: Id,
        cx: &ActContext,
        args: &[u8],
    ) -> Result<Vec<u8>, Refusal> {
        let mut known = self.known();
        if known.refuses.contains(op) {
            return Err(Refusal::new(words::NO_SCOPE, "not now"));
        }
        let state = match op {
            "describe" => return Ok(bytes(&known.describe(machine))),
            "output" => {
                let ask: ScopeOutputAsk = decode(args);
                let gone = || Refusal::new(words::OUTPUT_GONE, "gone");
                let data = known.payloads.get(&(ask.key, ask.name)).ok_or_else(gone)?;
                let stretch = data.get(ask.from as usize..(ask.from + ask.len) as usize);
                return stretch.map(<[u8]>::to_vec).ok_or_else(gone);
            }
            "choose" => {
                let ask: SlotAsk = decode(args);
                let offered = ask.options.iter().map(|one| one.id.clone());
                let machines = offered.filter(|id| id != PLACE_WAIT).collect();
                known.options.push(machines);
                let machine = known.picks.filter(|_| ask.slot == slots::PLACE);
                let next = known.slot_picks.pop_front();
                let pick = next.or(machine.map(|machine| machine.to_hex()));
                let pick = pick.unwrap_or_else(|| ask.default.clone());
                known.slot_asks.push(ask);
                let why = "the test's pick".into();
                return Ok(bytes(&SlotAnswer { pick, why }));
            }
            "quote" | "up" | "down" | "box" => return known.rent(op, cx, args),
            "launch" => {
                let ask: ScopeLaunch = decode(args);
                known.asked.push((op.into(), machine, ask.key));
                known.launches.push(ask.clone());
                let run = (machine, ask.key);
                if let Some(said) = known.fails_to_arm.take() {
                    let never = ScopeState::Ended {
                        end: end(words::NEVER_STARTED, None, 0),
                        outputs: Vec::new(),
                    };
                    known.runs.insert(run, never);
                    known.said.insert(run, said);
                    None
                } else if std::mem::take(&mut known.cannot_tell) {
                    known.runs.insert(run, ScopeState::CannotTell);
                    None
                } else {
                    let cutoff_at = ask.cutoff_at;
                    let running = ScopeState::Running { cutoff_at };
                    known.runs.insert(run, running.clone());
                    Some(running)
                }
            }
            "signal" => {
                let key = decode::<ScopeSignal>(args).key;
                known.asked.push((op.into(), machine, key));
                known.runs.get(&(machine, key)).cloned()
            }
            _ => {
                let run = (machine, decode::<ScopeKey>(args).key);
                match op {
                    "stop" => {
                        known.asked.push((op.into(), machine, run.1));
                        let stopped = ScopeState::Ended {
                            end: end(words::STOPPED, None, 1_500),
                            outputs: Vec::new(),
                        };
                        if let Some(run @ ScopeState::Running { .. }) = known.runs.get_mut(&run) {
                            *run = stopped;
                        }
                    }
                    "forget" => {
                        known.runs.remove(&run);
                        known.said.remove(&run);
                    }
                    // What the host said of a unit it failed to make comes after the state.
                    "look_up" if known.said.contains_key(&run) => {
                        let seen = ScopeLookedUp {
                            state: known
                                .runs
                                .get(&run)
                                .cloned()
                                .unwrap_or(ScopeState::NotKnown),
                            told: None,
                            ran_on: None,
                            so_far: None,
                            said: known.said.get(&run).cloned(),
                        };
                        return Ok(bytes(&seen));
                    }
                    _ => {}
                }
                let state = known.runs.get(&run).cloned();
                if let ("look_up", Some(state @ ScopeState::Running { .. })) = (op, &state) {
                    return Ok(bytes(&ScopeLookedUp {
                        state: state.clone(),
                        told: None,
                        ran_on: None,
                        so_far: known.so_far.get(&run.1).cloned(),
                        said: None,
                    }));
                }
                state
            }
        };
        Ok(bytes(&state.unwrap_or(ScopeState::NotKnown)))
    }

    /// The provider's own act: each word of the core not handed on yet, and what the sweep showed.
    fn hand_on(&self, view: &dyn View, core: &dyn CoreCalls) {
        view.scan(&BOX, &[]);
        let mut known = self.known();
        let sweep = known.sweep.take();
        let at = known.boxes.values().next().map(|one| one.place);
        let mut told = Vec::new();
        for one in known.boxes.values_mut() {
            told.extend(one.told.take().map(|word| (one.place, word)));
        }
        drop(known);
        let call = |operation, place, request: &[u8]| {
            let port = PortCall::new(ports::RENT, operation)
                .filled_by(PACK)
                .at(place);
            let reply = core.call_port(&port, request, None);
            assert!(matches!(reply, PortAnswer::Answered(_)), "{reply:?}");
        };
        for (place, word) in told {
            call(ports::RENT_UP_TOLD, place, &bytes(&word));
        }
        if let Some((report, place)) = sweep.zip(at) {
            call(ports::RENT_REPORT, place, &bytes(&report));
        }
    }
}

impl Known {
    fn describe(&self, machine: Id) -> ScopeFacts {
        let own = self.facts.get(&machine).cloned();
        let mut told = own.unwrap_or_else(|| facts(machine));
        for ((_, key), state) in self.runs.iter().filter(|((on, _), _)| *on == machine) {
            match state {
                ScopeState::Ended { .. } => told.ended.push(*key),
                ScopeState::Running { cutoff_at } if !self.quiet => {
                    told.running.push(RunningHere {
                        key: *key,
                        cutoff_at: *cutoff_at,
                    });
                }
                _ => {}
            }
        }
        // One card at most is held by a run here: the first that runs.
        if let (Some(card), Some(run)) = (told.devices.first_mut(), told.running.first()) {
            card.held_by = card.held_by.or(Some(run.key));
        }
        told
    }

    fn rent(&mut self, op: &str, cx: &ActContext, args: &[u8]) -> Result<Vec<u8>, Refusal> {
        let state = match op {
            "quote" => {
                if let Some(ask) = all_in::decode::<Ask>(args) {
                    return Ok(all_in::encode(&offer_for(ask, cx.at)));
                }
                let ask: RentQuoteAsk = decode(args);
                let or = |asked: String, own: &str| match asked.is_empty() {
                    true => own.to_string(),
                    false => asked,
                };
                return Ok(bytes(&RentTerms {
                    class: or(ask.class, "one-card"),
                    region: or(ask.region, "region-one"),
                    rate: RATE,
                    startup_ms: 60_000,
                    teardown_ms: 30_000,
                    rounding_ms: 1_000,
                    provider_ends_box: true,
                    quoted_at: cx.at,
                    kept_disk_rate: None,
                }));
            }
            "up" => {
                let up = up_of(args);
                let told = UpTold {
                    key: up.key,
                    sent: true,
                    word: String::new(),
                    not_confirmed: false,
                };
                let rented = Rented {
                    place: cx.place,
                    state: RentState::Asked,
                    term: None,
                    told: Some(told),
                    downs: Vec::new(),
                    down_answers: VecDeque::new(),
                    up,
                };
                self.boxes.insert(rented.up.key, rented);
                RentState::Asked
            }
            "down" => {
                let down: RentDown = decode(args);
                // A box its sweep shows is taken down by its name, under a key the provider never saw.
                let named = |one: &Rented| one.downs.iter().any(|d| d.resource == down.resource);
                let known = self.boxes.iter().find(|(_, one)| named(one));
                let key = known.map_or(down.key, |(key, _)| *key);
                let one = self.at(key, cx)?;
                one.downs.push(down);
                let gone = RentState::Gone { billed_ms: None };
                let answer = one.down_answers.pop_front().unwrap_or(gone);
                if matches!(answer, RentState::Gone { .. }) {
                    one.state = answer.clone();
                }
                answer
            }
            _ => {
                let one = self.at(decode::<RentLookUp>(args).key, cx)?;
                let mut told = bytes(&one.state);
                let up = matches!(one.state, RentState::Up { .. });
                told.extend(
                    one.term
                        .filter(|_| up)
                        .map(|term| bytes(&term))
                        .unwrap_or_default(),
                );
                return Ok(told);
            }
        };
        Ok(bytes(&state))
    }

    /// A box, found only where its account's rows stand, as at a real provider.
    fn at(&mut self, key: Id, cx: &ActContext) -> Result<&mut Rented, Refusal> {
        let here = |one: &&mut Rented| one.place.is_inside(&cx.place);
        let none = || Refusal::new(words::NO_SCOPE, "no account at the place this is judged at");
        self.boxes.get_mut(&key).filter(here).ok_or_else(none)
    }
}

fn stated(name: &str, data: &[u8]) -> ScopeOutput {
    ScopeOutput {
        name: name.into(),
        hash: BlobHash::of(data),
        bytes: data.len() as u64,
    }
}

/// The provider's exact offer for one box: its whole run at the stand-in's price, and the box until the job is over.
pub fn offer_for(ask: Ask, now: Moment) -> Offer {
    Offer {
        pack: STAND_IN,
        class: "one-card".into(),
        region: "region-one".into(),
        read_at: now,
        expires: Moment(now.0 + 300_000),
        ends_at: ask.limit,
        tariff: id("the price list"),
        opening: 0,
        maximum: RATE * ask.span.div_ceil(1_000),
        supported: true,
        custody_until: ask.limit,
        terms: Vec::new(),
        ask,
    }
}

/// What a create asks for, in the ordinary form or as the exact offer handed back.
fn up_of(args: &[u8]) -> RentUp {
    let Some(Up { key, offer }) = all_in::decode(args) else {
        return decode(args);
    };
    RentUp {
        key,
        account: offer.ask.rent.account,
        class: offer.class,
        region: offer.region,
        ends_at: offer.ends_at,
        link: Vec::new(),
        terms: None,
    }
}

pub struct StandIn(Declaration, Scope);

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let op = name.as_str().rsplit('.').next().unwrap();
        if op == "tell" {
            self.1.hand_on(view, core);
            return Ok(Answer::default());
        }
        let machine = match cx.actor.kind {
            HolderKind::Machine => cx.actor.id,
            _ => self.1.known().home.unwrap(),
        };
        let args = decode::<ActInput>(input).args;
        let output = self.1.answer(op, machine, cx, &args)?;
        let mut batch = Batch::new();
        if op == "up" {
            let key = up_of(&args).key;
            batch = batch.put(Draft::of(RowKey::by_id(BOX, key), BOX, cx.place, &key));
        }
        Ok(Answer {
            output,
            batch,
            ..Answer::default()
        })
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

/// A pack's body under the pin of an older declaration of it: the vault of before an upgrade.
pub struct Before<B>(pub Declaration, pub B);

impl<B: CompiledBody> CompiledBody for Before<B> {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.1.call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.1.hook(hook, cx, view, point)
    }
}

// ---- one machine ----

/// A vault with the pack and the stand-in, whose loops run at its ticks. The machine serves nothing yet ([`serving`]).
pub fn vault(rents: bool, asks: Option<&str>) -> (Vault, Scope) {
    let scope = Scope::default();
    let stand_in = scope.pack(rents, asks);
    (vault_of(&scope, stand_in, Build::default(), None), scope)
}

/// The same with one more pack, which calls `verb` for whoever calls it.
pub fn vault_with_a_caller_of(verb: Name) -> (Vault, Scope) {
    let (caller, its_body) = calling_pack::calling(verb);
    vault_with(caller, its_body)
}

/// The same with one more pack.
pub fn vault_with(
    pack: Declaration,
    its_body: impl CompiledBody + Send + Sync + 'static,
) -> (Vault, Scope) {
    let scope = Scope::default();
    let build = Build::default().with_pack(pack.clone(), its_body);
    let stand_in = scope.pack(false, None);
    (vault_of(&scope, stand_in, build, Some(pack)), scope)
}

/// The same with one more pack that offers and fills `port`, in a vault whose program was replaced: before, that pack
/// did neither and this one did not call it. The Owner did `prepare` then. Since, he has taken up this pack as today's
/// program links it, and not yet the other.
pub fn vault_from_before<T>(
    port: &Name,
    pack: Declaration,
    its_body: impl CompiledBody + Send + Sync + 'static,
    prepare: impl FnOnce(&mut Vault) -> T,
) -> (Vault, Scope, T) {
    let scope = Scope::default();
    let (stand_in, its_own) = scope.pack(false, None);
    let now = Build::default()
        .with_pack(declaration(), body())
        .with_pack(stand_in, its_own)
        .with_pack(pack.clone(), its_body);
    let before = now.linked_before(|was| {
        if ![&PACK, &pack.name].contains(&&was.name) {
            return;
        }
        was.version = Version::new(0, 0, 1);
        was.ports_offered.retain(|offered| offered.name != *port);
        was.ports_filled.retain(|filled| filled != port);
        was.verbs
            .retain(|verb| verb.fills.as_ref().is_none_or(|fills| fills.port != *port));
        for verb in &mut was.verbs {
            verb.ports.retain(|call| call.port != *port);
        }
    });
    let mut vault = Vault::open(before.clone());
    for pack in &before.compiled {
        vault.install(pack);
    }
    scope.known().home = Some(vault.this_machine().id);
    let prepared = prepare(&mut vault);
    vault.build = now;
    vault.reopen();
    vault.accept_upgrade(&declaration());
    (vault, scope, prepared)
}

/// The Owner sets a key at the project of `at`, in an act at that project: its value is set nowhere else.
pub fn set_project(vault: &mut Vault, at: Place, key: Name, value: Value) {
    let Axis::One(project) = at.project else {
        panic!("no project: {at:?}")
    };
    let place = SettingPlace::Project(project);
    let set = vault.owner_answer(SET, &SlotValue { key, place, value }, at);
    vault.done_or_confirmed(set, &SET);
}

fn vault_of(
    scope: &Scope,
    stand_in: (Declaration, StandIn),
    build: Build,
    more: Option<Declaration>,
) -> Vault {
    let build = build.with_pack(declaration(), body());
    let mut vault = Vault::open(build.with_pack(stand_in.0.clone(), stand_in.1));
    for pack in [declaration(), stand_in.0].iter().chain(&more) {
        vault.install(pack);
    }
    scope.known().home = Some(vault.this_machine().id);
    vault
}

/// The Owner names the pack that fills the scope and lets the machine run work.
pub fn serving(vault: &mut Vault) {
    vault.put_setting(keys::SCOPE_FILLED_BY, Value::Text(STAND_IN.as_str().into()));
    switch(vault, "on");
}

pub fn switch(vault: &mut Vault, execution: &'static str) {
    vault.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new(execution)));
}

/// `n` passes of both loops: the clock moves past their cadence each time.
pub fn passes(vault: &mut Vault, n: usize) {
    for _ in 0..n {
        vault.tick_after(31_000);
    }
}

pub fn pin(tag: &str) -> WorkloadPin {
    WorkloadPin {
        spec: tag.as_bytes().to_vec(),
        scope_form: STAND_IN,
        args: Vec::new(),
        request: Request::default(),
        network: NETWORK_NONE,
        require: Vec::new(),
        outputs: Vec::new(),
        retry_safe: true,
        resumable: false,
    }
}

/// An order of a pinned workload that waits as long as it takes.
pub fn order_of(workload: Id) -> PlaceArgs {
    PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    }
}

/// The Owner pins `pin` and orders it once at `at`, with what the test changes in the order.
pub fn order(
    vault: &mut Vault,
    pin: &WorkloadPin,
    at: Place,
    change: impl FnOnce(&mut PlaceArgs),
) -> Id {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, pin, at);
    let mut args = order_of(workload);
    change(&mut args);
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &args, at);
    placed.order
}

pub fn seen(vault: &mut Vault, order: Id) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, world())
}

/// Where a waiting order stands, as the same read tells it after the order.
pub fn stands(vault: &mut Vault, order: Id) -> OrderStands {
    let read: (OrderSeen, OrderStands) =
        vault.owner(verbs::ORDER_READ, &OrderRef { order }, world());
    read.1
}

pub fn cancel(vault: &mut Vault, order: Id) -> OrderState {
    let (why, key) = (words::STOPPED, None);
    let args = CancelArgs { order, why, key };
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &args, world());
    outcome.state
}

/// The key attempt `n` of the order runs under.
pub fn key_of(seen: &OrderSeen, n: u16) -> Id {
    let placed = seen.placements.iter().find(|(m, _)| *m == n);
    placed.expect("the attempt is placed").1.key
}

/// Why an open order does not start on `machine`: each word with the Setting it names.
pub fn reasons(state: &OrderState, machine: Id) -> Vec<(Name, Option<Name>)> {
    let OrderState::Open { blocked, .. } = state else {
        panic!("the order is not open: {state:?}")
    };
    let own = blocked.iter().filter(|one| one.machine == Some(machine));
    own.map(|one| (one.word.clone(), one.key.clone())).collect()
}

pub fn has(state: &OrderState, word: Name) -> bool {
    matches!(state, OrderState::Open { blocked, .. } if blocked.iter().any(|one| one.word == word))
}

// ---- two machines ----

pub struct Rig {
    pub home: Vault,
    pub node: Vault,
    pub home_id: Id,
    pub node_id: Id,
    pub scope: Scope,
    pub boot: u64,
    pub seq: u64,
    publishes: bool,
}

/// So much of something, and so much of it free: memory, or threads.
pub fn capacity(total: u64, free: u64) -> Option<Capacity> {
    Some(Capacity {
        total,
        free,
        leased: 0,
        ceiling: total,
    })
}

fn load(pressure: Option<u32>, ram: Option<Capacity>, running: &[Id]) -> Load {
    Load {
        threads: capacity(16, 16),
        ram,
        unheld_mib: None,
        load_milli: None,
        pressure,
        cards: Vec::new(),
        running: running.iter().map(|key| (*key, None)).collect(),
        strengths: Vec::new(),
    }
}

/// A published reading of one machine, fresh at 1,000 ms.
pub fn snapshot(pressure: Option<u32>, ram: Option<Capacity>) -> Snapshot {
    let at = Moment(1_000);
    let (machine, membership, boot, seq) = (id("card"), 1, 1, 1);
    Snapshot {
        stamp: Stamp {
            machine,
            membership,
            boot,
            seq,
            at,
        },
        age_ms: 0,
        stale: false,
        load: load(pressure, ram, &[]),
        places: Vec::new(),
    }
}

fn every(period_ms: u64) -> Value {
    let first = None;
    Trigger::Every { period_ms, first }.to_value()
}

impl Rig {
    pub fn open() -> Rig {
        Rig::of(vault(false, None))
    }

    pub fn of((mut home, scope): (Vault, Scope)) -> Rig {
        home.never_ask_for_reversible_work();
        for loops in [keys::LOOP_PLACE_EVERY, keys::LOOP_SERVE_EVERY, fleet::EVERY] {
            home.put_setting(loops, every(3_600_000));
        }
        serving(&mut home);
        let mut node = home.pair_a_second_machine();
        let (home_id, second) = (home.this_machine().id, node.this_machine());
        let powers = [REPORT, jobs::LOOP_SERVE, HISTORY, NOTE];
        home.give(second, None, &powers, Reach::Vault);
        home.give_a_full_copy(&mut node);
        Rig {
            home,
            node,
            home_id,
            node_id: second.id,
            scope,
            boot: 1,
            seq: 0,
            publishes: false,
        }
    }

    /// The two machines tell each other all they have.
    pub fn sync(&mut self) {
        // Placing deletes the wait changes that serving wrote: a copy may cross that delete on its way.
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    /// One placing pass at home, told to the other machine.
    pub fn place(&mut self) -> PassReport {
        let placed = self.home.owner(jobs::LOOP_PLACE, &(), world());
        self.sync();
        placed
    }

    /// One serving pass on each machine, told to the other.
    pub fn serve(&mut self) {
        let _: PassReport = self.home.owner(jobs::LOOP_SERVE, &(), world());
        self.serve_node();
    }

    /// The node hears what is new, serves once and tells home.
    pub fn serve_node(&mut self) -> PassReport {
        self.sync();
        let there = self.node.as_this_machine(jobs::LOOP_SERVE, &(), world());
        let report = decode(&done(there, &jobs::LOOP_SERVE).0);
        self.sync();
        report
    }

    /// Both machines' clock moves on.
    pub fn later(&mut self, ms: u64) {
        self.home.machine.later(ms);
    }

    /// An order of a workload of its own, for `machine` alone.
    pub fn asked(&mut self, tag: &str, machine: Id, at: Place) -> PlaceArgs {
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &pin(tag), at);
        let machines = vec![machine];
        PlaceArgs {
            limits: Limits {
                machines,
                ..Limits::default()
            },
            retry_on: vec![words::EXITED],
            ..order_of(workload)
        }
    }

    pub fn order(&mut self, tag: &str, machine: Id, at: Place) -> Id {
        let asked = self.asked(tag, machine, at);
        let placed: OrderOutcome = self.home.owner(verbs::ORDER_PLACE, &asked, at);
        placed.order
    }

    /// The order as the Owner reads it at home, and why it does not start on the node.
    pub fn seen(&mut self, order: Id) -> OrderSeen {
        seen(&mut self.home, order)
    }

    pub fn why(&mut self, order: Id) -> Vec<Name> {
        let reasons = reasons(&self.seen(order).state.state, self.node_id);
        reasons.into_iter().map(|(word, _)| word).collect()
    }

    /// One who may call `powers` at `at` and is a member there.
    pub fn member(&mut self, label: &str, at: Place, powers: &[Name]) -> LetIn {
        let member = self.home.let_in(label, Some(at));
        let holder = Holder::person(member.person);
        self.home.give(holder, None, powers, Reach::At(at));
        member
    }

    /// A sample of the node now: it has room, and `running` are the keys it runs.
    pub fn sample(&mut self, running: &[Id]) -> Sample {
        self.sampled(Some(10), capacity(1_000, 900), running)
    }

    fn sampled(&mut self, pressure: Option<u32>, ram: Option<Capacity>, running: &[Id]) -> Sample {
        self.seq += 1;
        Sample {
            stamp: Stamp {
                machine: self.node_id,
                membership: 1,
                boot: self.boot,
                seq: self.seq,
                at: Moment(self.node.now()),
            },
            load: load(pressure, ram, running),
            probes: Vec::new(),
        }
    }

    /// The node's own report: the keys it runs, and what its sampler measured.
    pub fn report(&mut self, running: &[Id], sampled: Vec<Sampled>) {
        let told = Reported::new(self.sample(running), sampled);
        done(self.node.as_this_machine(REPORT, &told, world()), &REPORT);
    }

    /// The node's own report of its load, not published yet.
    pub fn load(&mut self, pressure: Option<u32>, ram: Option<Capacity>) {
        let told = self.sampled(pressure, ram, &[]);
        done(self.node.as_this_machine(REPORT, &told, world()), &REPORT);
    }

    /// The node reports its load and home publishes it.
    pub fn measured(&mut self, pressure: Option<u32>, ram: Option<Capacity>) {
        self.load(pressure, ram);
        self.publish();
    }

    /// The pack's own job at home makes the node's last sample its published one.
    pub fn publish(&mut self) {
        self.sync();
        if !std::mem::replace(&mut self.publishes, true) {
            self.home.put_setting(fleet::EVERY, every(1_000));
        }
        self.home.tick_after(1_500);
        self.sync();
    }

    /// The history as the Owner reads it at home.
    pub fn history(&mut self, ask: &HistoryAsk) -> HistoryPage {
        self.home.owner(HISTORY, ask, world())
    }

    /// Attempt `n` of `order` as the merged history tells it to the Owner.
    pub fn run(&mut self, order: Id, n: u16) -> RunSeen {
        let page = self.history(&merged());
        let run = page.entries.into_iter().find_map(|entry| match entry.what {
            HistoryWhat::Run(run) if (entry.at.order, entry.at.attempt) == (order, Some(n)) => {
                Some(*run)
            }
            _ => None,
        });
        run.expect("the run is on the first page")
    }

    /// The key attempt `n` of `order` runs under.
    pub fn key(&mut self, order: Id, n: u16) -> Id {
        key_of(&self.seen(order), n)
    }

    /// The history as `member` reads it at `at`.
    pub fn history_of(&mut self, member: &LetIn, ask: &HistoryAsk, at: Place) -> HistoryPage {
        self.home.done_by(Some(member.key), HISTORY, ask, at)
    }
}

/// The runs of every machine, with no filter.
pub fn merged() -> HistoryAsk {
    HistoryAsk {
        of: HistoryOf::Merged,
        ..HistoryAsk::default()
    }
}

// ---- the pack's body on rows alone ----

/// The pack's body called on a Store in memory, with no vault and no port: for what a crossing of two acts does, and
/// for rows no verb writes or loses.
pub struct Rows {
    pub store: Store,
    pub write: WriteHandle,
    pub at: u64,
    pub settings: BTreeMap<Name, Value>,
    /// Who the rows it writes are stamped by.
    pub who: Id,
    /// The machine and the Owner the core names, where the test has them. That Owner set whatever Setting is not at
    /// its default.
    pub known: Option<(Id, Id)>,
    /// The calls come from the body of another pack.
    pub relayed: bool,
    serial: u64,
}

impl Rows {
    pub fn new(rows: impl IntoIterator<Item = (RowKey, Row)>) -> Rows {
        let (store, mut write) = Store::open_in_memory();
        let ops = rows.into_iter().map(|(key, row)| Op::Put { key, row });
        let ops = ops.collect();
        let expects = Vec::new();
        write.apply(Change { expects, ops }).unwrap();
        let settings = declaration().keys.into_iter();
        Rows {
            store,
            write,
            at: 1,
            settings: settings.map(|key| (key.name, key.default)).collect(),
            who: id("writer"),
            known: None,
            relayed: false,
            serial: 0,
        }
    }

    /// The same once more: what is written to one of the two is not in the other.
    pub fn copy(&self) -> Rows {
        let now = self.store.snapshot();
        let rows = now.raw_rows().map(|(key, row)| (key.clone(), row.clone()));
        Rows {
            at: self.at,
            settings: self.settings.clone(),
            who: self.who,
            known: self.known,
            relayed: self.relayed,
            serial: self.serial,
            ..Rows::new(rows)
        }
    }

    pub fn call(
        &self,
        who: Holder,
        at: Place,
        verb: Name,
        args: &impl Serialize,
    ) -> Result<Answer, Refusal> {
        self.call_for(who, who, at, verb, args)
    }

    pub fn call_for(
        &self,
        actor: Holder,
        for_whom: Holder,
        place: Place,
        verb: Name,
        args: &impl Serialize,
    ) -> Result<Answer, Refusal> {
        let cx = ActContext {
            actor,
            for_whom,
            place,
            at: Moment(self.at),
            act: id(&format!("act {}", self.serial)),
            settings: self.settings.clone(),
            scope: ScopeValue::nothing(actor.id, Moment(self.at)),
        };
        let input = frame(bytes(args)).encode();
        body().call(&verb, &cx, &self.store.snapshot(), &input, &Alone(self))
    }

    /// The whole batch, or none of it when a row it read has changed.
    pub fn apply(&mut self, batch: Batch) -> Result<(), Refusal> {
        self.serial += 1;
        let stamp = RowStamp {
            who: self.who,
            when: Moment(self.at),
            basis: id(&self.serial.to_string()),
            machine: self.who,
        };
        let change = Change::from_batch(batch, &stamp);
        self.write.apply(change).map(drop)
    }

    /// A call that is done and lands.
    pub fn run<T: DeserializeOwned>(
        &mut self,
        who: Holder,
        at: Place,
        verb: Name,
        args: &impl Serialize,
    ) -> T {
        let answer = self.call(who, at, verb, args).unwrap();
        self.apply(answer.batch).unwrap();
        decode(&answer.output)
    }

    /// Writes what stands of a machine, as its own passes leave it.
    pub fn tell(&mut self, machine: &Machine) {
        /// The scope the last serving pass went by.
        #[derive(Serialize)]
        struct Observed {
            scope: Name,
            ack: Option<Id>,
        }
        let Machine { offer, report, .. } = machine;
        let own = offer.facts.machine;
        self.who = own;
        if machine.reports {
            self.put(HEAD, own, report);
        }
        let offered = row(RowKey::by_id(kinds::OFFER, own), offer);
        // Whatever mark the settings hold is the Owner's.
        let mark = |key: &Name| match self.settings[key].as_int() {
            Some(mark) => VerifiedMark::Owner(mark as u64),
            None => VerifiedMark::NotSet,
        };
        let marks = AdmissionRecord::Policy(PolicyObservation {
            machine: own,
            offer_seen_at: offer.seen_at,
            offer_hash: BlobHash::of(&offered.body),
            generation: machine.reports.then(|| Generation::of(&report.stamp)),
            measured: machine.reports,
            marks: EffectiveMarks {
                pressure_high_permille: mark(&keys::MACHINE_PRESSURE_HIGH_PERMILLE),
                free_floor_permille: mark(&keys::MACHINE_FREE_FLOOR_PERMILLE),
                ..EffectiveMarks::defaults()
            },
            origins: MarkOrigins::default(),
        });
        let mut pass = Batch::new();
        if machine.offers {
            pass = pass.put(offered);
        }
        if machine.offers && machine.marks {
            pass = pass.put(row(RowKey::by_id(ADMISSION, own), &marks));
        }
        self.apply(pass).unwrap();
        if machine.acks {
            let (scope, ack) = (STAND_IN, None);
            self.put(kinds::DRAIN_ACK, own, &Observed { scope, ack });
        }
        if machine.boxed {
            self.put(kinds::BOX, own, &gone_box(own));
        }
        if let Some(hold_until) = machine.refused {
            let held = Cooldown {
                machine: own,
                refused: Refused::Start,
                account: None,
                seen_at: offer.seen_at,
                hold_until,
            };
            let key = [&own.to_stored()[..], b"/"].concat();
            let held = row(RowKey::new(COOLDOWN, key), &held);
            self.apply(Batch::new().put(held)).unwrap();
        }
        let trees = cache::Sample {
            stamp: report.stamp.clone(),
            roots: machine.trees.iter().map(warm_root).collect(),
            served: None,
        };
        let told = self.call(Holder::machine(own), world(), cache::REPORT, &trees);
        self.apply(told.unwrap().batch).unwrap();
    }

    fn put(&mut self, table: Name, machine: Id, form: &impl Serialize) {
        let row = row(RowKey::by_id(table, machine), form);
        self.apply(Batch::new().put(row)).unwrap();
    }
}

/// A row in its stored form, at the place that holds every other.
fn row(key: RowKey, form: &impl Serialize) -> Draft {
    let kind = key.table.clone();
    Draft::in_form(key, kind, world(), form).unwrap()
}

/// What stands of one machine on rows alone ([`Rows::tell`]).
#[derive(Clone, Debug)]
pub struct Machine {
    pub offer: OfferRow,
    pub report: Snapshot,
    /// Whether its offer stands, and its published report.
    pub offers: bool,
    pub reports: bool,
    /// The pass that made the offer left the marks it went by, and which scope it saw.
    pub marks: bool,
    pub acks: bool,
    /// The warm trees on its disks: the lane of each, and the name an order wishes for it by.
    pub trees: Vec<(&'static str, &'static str)>,
    /// It is a box of the provider's.
    pub boxed: bool,
    /// A carrier saw it refuse a start, and holds work off it until then.
    pub refused: Option<Moment>,
}

impl Machine {
    /// An idle one with two cards that takes any work, measured a second ago. It maps a scratch in each of the lanes
    /// `a` and `b`.
    pub fn idle(machine: Id, now: Moment) -> Machine {
        let mut told = facts(machine);
        told.devices = vec![card("gpu0", None), card("gpu1", None)];
        told.bounds.push(BOUND);
        let mut report = snapshot(Some(10), capacity(64_000, 64_000));
        let at = Moment(now.0 - 1_000);
        (report.stamp.machine, report.stamp.at) = (machine, at);
        let mapped = ["a", "b"].map(|lane| Disk {
            mount: scratch(lane),
            reserve: 0,
            at,
            age_ms: 0,
            state: State::Known(reading(200, 150), false),
        });
        report.places = mapped.into();
        Machine {
            offer: OfferRow {
                facts: told,
                execution: Name::new("on"),
                network: Vec::new(),
                roles: Vec::new(),
                accepts: Name::new("any"),
                keep_free: KeepFree::default(),
                drain_cleared_at: None,
                rented: None,
                seen_at: now,
            },
            report,
            offers: true,
            reports: true,
            marks: true,
            acks: true,
            trees: Vec::new(),
            boxed: false,
            refused: None,
        }
    }

    pub fn id(&self) -> Id {
        self.offer.facts.machine
    }
}

/// The scratch that the lane `facet(lane)` maps on a volume of its own.
pub fn scratch(lane: &str) -> Mount {
    Mount {
        id: id(&format!("the scratch of {lane}")),
        role: SCRATCH,
        volume: id(&format!("the volume of {lane}")),
        lane: facet(lane),
        floor: 0,
        booked: 0,
        quota: None,
    }
}

/// So many MiB of a disk, and so many of them free.
pub fn reading(total: u64, free: u64) -> Reading {
    Reading {
        total,
        free,
        used: total - free,
        folders: Vec::new(),
    }
}

/// A root in one lane with one tree that is ready and that nothing uses.
fn warm_root((lane, name): &(&str, &str)) -> Root {
    let tree = Tree {
        key: cache::key(name),
        generation: 1,
        stage: Stage::Ready,
        charge: Some(1),
        made_at: Moment(1),
        last_use: Moment(1),
        uses: 1,
        live: 0,
        bookings: 0,
        kept: false,
    };
    Root {
        id: id(&format!("the root of {name} in {lane}")),
        volume: id(&format!("the volume of {lane}")),
        lane: facet(lane),
        trees: Some(vec![tree]),
    }
}

/// The box that `machine` was. It is gone, so no loop asks its provider about it; its row still names the machine.
fn gone_box(machine: Id) -> BoxRow {
    BoxRow {
        provider: STAND_IN,
        account: id("account"),
        line: id("line"),
        order: id("rented for"),
        n: 1,
        state: BoxState::Gone,
        resource: None,
        machine: Some(machine),
        ends_at: Moment(1),
        keep_until: None,
        rate: RATE,
        quote: RATE,
        hold: None,
        up_told: Some(true),
        let_go_owed: false,
        rented_at: None,
        downs: 0,
        down_at: None,
    }
}

static KEYS: LazyLock<BTreeMap<Name, KeyDecl>> = LazyLock::new(|| {
    let keys = declaration().keys.into_iter();
    keys.map(|key| (key.name.clone(), key)).collect()
});

/// The core of a body on rows alone: it names the machine and the Owner, and what the Owner set. Every other call
/// fails the test.
struct Alone<'a>(&'a Rows);

impl CoreCalls for Alone<'_> {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no {verb}")))
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        let untold = || Refusal::new(words::NO_SUCH_ENTRY, "this core tells of no Owners");
        let known = self.0.known;
        known.map(|(_, owner)| vec![owner]).ok_or_else(untold)
    }
    fn called_by_a_body(&self) -> bool {
        self.0.relayed
    }
    fn setting_origin(&self, key: &Name) -> Result<SettingOrigin, Refusal> {
        let who = Holder::person(self.owners()?[0]);
        let (declared, value) = (&KEYS[key], self.0.settings[key].clone());
        let set = SigningAct {
            act: id("the Owner sets it"),
            at: Moment(1),
            who,
        };
        let changed = value != declared.default;
        Ok(SettingOrigin {
            value,
            mark: declared.set_by,
            acts: changed.then_some(set).into_iter().collect(),
        })
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    /// As the Gate answers it: the call names no filler and no other place, and the request is read.
    fn call_port(&self, call: &PortCall, asked: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        let identity = PortCall::new(gate_facts::PORT, gate_facts::HOME_IDENTITY);
        match self.0.known {
            Some((machine, _)) if *call == identity => {
                HomeIdentityRequest::read(asked).expect("the Gate reads the request");
                let vault = Some(id("vault"));
                PortAnswer::Answered(HomeIdentityAnswer { vault, machine }.encode())
            }
            _ => panic!("no port here: {}", call.port),
        }
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!()
    }
}
