//! Machine and provider stand-ins with the GPU pack's declared operation signatures.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::decider::PLACE_WAIT;
use pack_gpu_jobs::forms::all_in::{self, Ask, Offer, Up};
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{PACK, declaration, ports, scope_bounds, words};
use proofs_host::decode;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

#[path = "order.rs"]
mod orders;
pub use orders::*;

/// The stand-in's one row for each box: its own act may hand something on only at a place where it read a row.
pub const BOX: Name = Name::new("stand-in.box");
pub const RATE: u64 = 3;

pub fn id(tag: &str) -> Id {
    Id::of(Purpose::new("gpu.test_runs"), &[tag.as_bytes()])
}

pub fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

pub fn end(cause: Name, exit: Option<i32>, occupied_ms: u64) -> End {
    End {
        cause,
        occupied_ms,
        exit,
        checkpoint: None,
    }
}

#[derive(Clone, Default)]
pub struct Scope(Arc<Mutex<Known>>);

#[derive(Default)]
pub struct Known {
    /// The machine that serves when a person or the pack calls the pass.
    pub home: Option<Id>,
    pub facts: BTreeMap<Id, ScopeFacts>,
    pub runs: BTreeMap<(Id, Id), ScopeState>,
    pub payloads: BTreeMap<(Id, String), Vec<u8>>,
    pub so_far: BTreeMap<Id, Vec<ScopeOutput>>,
    /// The ports' entries that are refused now, by their last word.
    pub refuses: BTreeSet<&'static str>,
    /// The machines list no running key, though they know it when they are asked for it.
    pub quiet: bool,
    /// Every launch, stop and signal: the entry, the machine and the key.
    pub asked: Vec<(String, Id, Id)>,
    pub launches: Vec<ScopeLaunch>,
    pub picks: Option<Id>,
    /// What it picks at its next questions, of whatever slot. After them `picks` holds, and else the rule's own pick.
    pub slot_picks: VecDeque<String>,
    pub slot_asks: Vec<SlotAsk>,
    /// What it was offered each time, without the wait: a dry pick (`PickSeen`) names machines alone.
    pub options: Vec<Vec<String>>,
    pub boxes: BTreeMap<Id, Rented>,
    pub next_box: Option<RentState>,
    pub sweep: Option<RentReport>,
    pub next_failure: Option<LaunchFailure>,
    /// What the host said of each unit it failed to make, by machine and key: a look-up tells it after the state.
    pub said: BTreeMap<(Id, Id), String>,
}

pub enum LaunchFailure {
    NeverStarted(String),
    CannotTell,
}

pub struct Rented {
    pub up: RentUp,
    place: Place,
    pub state: RentState,
    pub term: Option<(bool, u64, Moment)>,
    /// What the core told of the create, handed on once; `None`: nothing yet.
    pub told: Option<UpTold>,
    pub downs: Vec<RentDown>,
    /// The next answers to a request to take the box down; after them it goes.
    pub down_answers: VecDeque<RentState>,
}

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

    pub fn tell(&self, machine: Id, change: impl FnOnce(&mut ScopeFacts)) {
        let mut known = self.known();
        change(known.facts.entry(machine).or_insert_with(|| facts(machine)));
    }

    pub fn end(&self, machine: Id, key: Id, cause: Name, exit: Option<i32>, occupied_ms: u64) {
        self.ended(machine, key, end(cause, exit, occupied_ms), &[]);
    }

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

    pub fn writes(&self, key: Id, name: &str, data: &[u8]) {
        let mut known = self.known();
        let files = known.so_far.entry(key).or_default();
        files.retain(|file| file.name != name);
        files.push(stated(name, data));
        known.payloads.insert((key, name.into()), data.to_vec());
    }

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
        let d = Self::declaration(STAND_IN, rents, asks, launch_host);
        (d.clone(), StandIn(d, self.clone()))
    }

    fn declaration(name: Name, rents: bool, asks: Option<&str>, launch_host: bool) -> Declaration {
        let entry = |op: &str| Name::parse(&format!("{name}.{op}")).unwrap();
        let rows = entry("rows");
        let mut d = Declaration::new(name.clone(), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(entry("box"), entry("box"), Shape::Table)];
        d.effects = vec![EffectDecl {
            name: rows.clone(),
            guarded: false,
        }];
        use ports::{DECIDE, RENT, SCOPE};
        let offered = declaration().ports_offered;
        let signature = |port: &Name, op: &Name| {
            let line = offered.iter().find(|p| p.name == *port).unwrap();
            let op = line.operation(op).unwrap();
            (op.request.clone(), op.answer.clone())
        };
        for (op, port, operation) in [
            ("describe", SCOPE, ports::SCOPE_DESCRIBE),
            ("look_up", SCOPE, ports::SCOPE_LOOK_UP),
            ("output", SCOPE, ports::SCOPE_OUTPUT),
            ("choose", DECIDE, ports::DECIDE_CHOOSE),
            ("quote", RENT, ports::RENT_QUOTE),
            ("box", RENT, ports::RENT_LOOK_UP),
        ] {
            let (ask, told) = signature(&port, &operation);
            d.verbs
                .push(VerbDecl::read(entry(op), ask, told).filling(port, operation));
        }
        let effects = std::slice::from_ref(&rows);
        for (op, port, operation) in [
            ("launch", SCOPE, ports::SCOPE_LAUNCH),
            ("stop", SCOPE, ports::SCOPE_STOP),
            ("signal", SCOPE, ports::SCOPE_SIGNAL),
            ("forget", SCOPE, ports::SCOPE_FORGET),
            ("up", RENT, ports::RENT_UP),
            ("down", RENT, ports::RENT_DOWN),
        ] {
            let (ask, told) = signature(&port, &operation);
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
        d
    }
}

pub trait Backend {
    fn answer(&self, op: &str, cx: &ActContext, args: &[u8]) -> Result<Vec<u8>, Refusal>;

    fn hand_on(&self, _: &dyn View, _: &dyn CoreCalls) {
        panic!("no rent reports on this backend");
    }
}

pub fn named<B: Backend>(
    name: Name,
    backend: B,
    ops: &[&str],
    errors: &[Name],
) -> (Declaration, StandIn<B>) {
    let d = operations(name, ops, errors);
    (d.clone(), StandIn(d, backend))
}

pub fn operations(name: Name, ops: &[&str], errors: &[Name]) -> Declaration {
    let mut d = Scope::declaration(name, ops.contains(&"tell"), None, false);
    if !ops.contains(&"up") {
        d.kinds.clear();
    }
    d.verbs.retain(|v| ops.contains(&operation(&v.name)));
    d.ports_filled.retain(|p| {
        d.verbs
            .iter()
            .any(|v| v.fills.as_ref().is_some_and(|line| &line.port == p))
    });
    d.grant_asked.powers = d.verbs.iter().map(|v| v.power.clone()).collect();
    d.words.error_words.extend(errors.iter().cloned());
    assert_eq!(d.verbs.len(), ops.len());
    d
}

fn operation(name: &Name) -> &str {
    name.as_str().rsplit('.').next().unwrap()
}

impl Backend for Scope {
    fn answer(&self, op: &str, cx: &ActContext, args: &[u8]) -> Result<Vec<u8>, Refusal> {
        let mut known = self.known();
        let machine = match cx.actor.kind {
            HolderKind::Machine => cx.actor.id,
            _ => known.home.unwrap(),
        };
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
                let run = (machine, ask.key);
                let cutoff_at = ask.cutoff_at;
                known.asked.push((op.into(), machine, ask.key));
                known.launches.push(ask);
                let state = match known.next_failure.take() {
                    Some(LaunchFailure::NeverStarted(said)) => {
                        known.said.insert(run, said);
                        ScopeState::Ended {
                            end: end(words::NEVER_STARTED, None, 0),
                            outputs: Vec::new(),
                        }
                    }
                    Some(LaunchFailure::CannotTell) => ScopeState::CannotTell,
                    None => ScopeState::Running { cutoff_at },
                };
                known.runs.insert(run, state.clone());
                // A failed launch is first visible to look-up.
                matches!(state, ScopeState::Running { .. }).then_some(state)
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
                let state = self.next_box.take().unwrap_or(RentState::Asked);
                let rented = Rented {
                    place: cx.place,
                    state: state.clone(),
                    term: None,
                    told: Some(told),
                    downs: Vec::new(),
                    down_answers: VecDeque::new(),
                    up,
                };
                self.boxes.insert(rented.up.key, rented);
                state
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

pub struct StandIn<B = Scope>(Declaration, B);

impl<B: Backend> CompiledBody for StandIn<B> {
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
        let op = operation(name);
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .expect("a declared operation");
        let args = core_pack_api::read_input(verb, &cx.place, input)?.args;
        if op == "tell" {
            self.1.hand_on(view, core);
            return Ok(Answer::default());
        }
        let output = self.1.answer(op, cx, &args)?;
        let mut batch = Batch::new();
        if op == "up" {
            let key = up_of(&args).key;
            let table = self.0.kinds[0].table.clone();
            batch = batch.put(Draft::of(
                RowKey::by_id(table.clone(), key),
                table,
                cx.place,
                &key,
            ));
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
