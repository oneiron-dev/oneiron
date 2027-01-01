//! The list of models a bound lead's own definition names, read as the lead itself: once before an
//! attempt, so that a definition that cannot be read costs no take, and again on the one line that
//! takes. What the second read says is what the win runs from. An input that runs again after its
//! provider had no capacity is not taken again: that attempt runs from what the first read says. Of
//! the whole answer only the list, the id and the version are kept.

use super::record::{Source, StartEntry};
use super::{
    ClockResult, InvalidProfile, ModelEntry, Profile, Reply, ResolvedEntry, TAKE, Unavailable,
    boxed_turn, open_key, resolve_entry, valid, validate_entries,
};
use core_gate::types::CallId;
use core_rows::scope::Place;
use host_door_client::{
    OwnKey, ROUNDS, SIGN_THIS_FIRST, ask_calls, fresh_name, proofs_as, sign_asked,
};
use serde::Deserialize;
use serde_json::{Value, json};

const GET: &str = "agentdef.get";

/// The newest version of the bound definition, as one read of the lead's gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sampled {
    definition: String,
    version: u32,
    entries: Vec<ModelEntry>,
}

/// The one list a win chooses from, taken whole: the bound definition's own when it names any
/// model, else the profile's, else none (the old command). A name that only the profile knows does
/// not reach past a definition's list.
pub(super) fn resolve(
    sampled: Option<&Sampled>,
    profile: Option<&[ModelEntry]>,
    requested: Option<String>,
) -> ResolvedEntry {
    let own = sampled
        .map(|s| s.entries.as_slice())
        .filter(|list| !list.is_empty());
    let mut resolved = resolve_entry(own.or(profile), requested);
    resolved.start.source = match (own, profile) {
        (Some(_), _) => Source::Definition,
        (None, Some(_)) => Source::Profile,
        (None, None) => Source::Legacy,
    };
    resolved.start.definition = sampled.map(|s| s.definition.clone());
    resolved.start.definition_version = sampled.map(|s| s.version);
    resolved
}

/// The same choice for an input that runs again, `first` being what its refused attempt was started
/// with: the list that stands now, and the same request. When that request now chooses another
/// entry, the first one stays for as long as its own list still names it. In any other list its
/// name says nothing.
pub(super) fn resolve_again(
    sampled: Option<&Sampled>,
    profile: Option<&[ModelEntry]>,
    first: &StartEntry,
) -> ResolvedEntry {
    // A definition's list by its id, over its versions; the profile's by none.
    let list = |s: &StartEntry| (s.source == Source::Definition).then(|| s.definition.clone());
    let asked = resolve(sampled, profile, first.requested.clone());
    if asked.start.entry == first.entry || list(&asked.start) != list(first) {
        return asked;
    }
    let kept = resolve(sampled, profile, first.entry.clone());
    if kept.start.entry == first.entry {
        kept
    } else {
        asked
    }
}

impl Profile {
    /// The first definition read and, only within one world, its possible fallback. A lane
    /// across worlds reads the definition at the lead's install alone.
    fn definition_places(&self) -> (Place, Option<Place>) {
        match &self.lane_of {
            Some(set) if set.all_worlds && set.place.world != self.place.world => (set.place, None),
            Some(set) if set.place != self.place => (self.place, Some(set.place)),
            _ => (self.place, None),
        }
    }

    /// The lead's key is proven and it reads its bound definition now: what that says, `None` for a
    /// lead bound to none. With a definition that it cannot run from, this is no profile to run
    /// with: neither its own list nor the old command stands in.
    pub(super) fn lead_ready(&self) -> ClockResult<Option<Sampled>> {
        valid(self.prove_lead()?)?;
        let Some(definition) = &self.definition else {
            return Ok(None);
        };
        let (place, fallback) = self.definition_places();
        let read = |at: Place| {
            let name = fresh_name();
            let args = json!({"definition": definition, "version": null});
            self.call_at(&self.lead_key, &json!(at), GET, args, &name)
                .map(|reply| (name, reply))
        };
        let (name, reply) = read(place)?;
        if let Some(sampled) = self.sampled(definition, &name, &reply) {
            return Ok(Some(sampled));
        }
        let home = fallback.ok_or(InvalidProfile)?;
        let (name, reply) = read(home)?;
        self.sampled_at(definition, &name, &reply, home, &[home])
            .map(Some)
            .ok_or(InvalidProfile)
    }

    /// The take named `call`, told on one line behind the lead's fresh read of `definition`. The
    /// door answers a line's calls in their order with no other line between them, so a save counts
    /// for this take or comes after it. While the take waits for the carrier's signature nothing is
    /// taken: the whole line is told again, the read with it. The read is `None` when the line that
    /// took could not read the definition.
    pub(super) fn take_with_definition(
        &self,
        definition: &str,
        call: &str,
        expect_entry: Option<&str>,
    ) -> ClockResult<(Reply, Option<Sampled>)> {
        let (lead, carrier) = (open_key(&self.lead_key)?, open_key(&self.carrier_key)?);
        let (place, fallback) = self.definition_places();
        for _round in 0..=ROUNDS {
            let read = fresh_name();
            let args = || json!({"definition": definition, "version": null});
            let mut line = vec![self.told_at(&lead, place, GET, args(), &read)?];
            // A fallback must be on the taking line too: a later read could see a later save.
            // Use it only for a non-done room read, never to override a bad or inactive definition.
            let retry = fallback.map(|home| (home, fresh_name()));
            if let Some((home, name)) = &retry {
                line.push(self.told_at(&lead, *home, GET, args(), name)?);
            }
            line.push(self.told_at(
                &carrier,
                self.place,
                TAKE,
                self.wake_args(expect_entry),
                call,
            )?);
            let answers = ask_calls(&self.seats, &line)?;
            let take = answers.last().ok_or(Unavailable)?;
            if take["error"]["data"]["word"] == SIGN_THIS_FIRST
                && sign_asked(&self.seats, &carrier, call)? > 0
            {
                continue;
            }
            let sampled = match retry {
                Some((home, name)) if answers[0]["result"]["answer"] != "done" => {
                    self.sampled_at(definition, &name, &answers[1], home, &[home])
                }
                _ => self.sampled(definition, &read, &answers[0]),
            };
            return Ok((self.wake_reply(TAKE, call, take)?, sampled));
        }
        Err(Unavailable)
    }

    /// One call of a line, with a proof of its own.
    fn told_at(
        &self,
        key: &OwnKey,
        place: Place,
        verb: &str,
        args: Value,
        name: &str,
    ) -> ClockResult<String> {
        let proof = proofs_as(&self.seats, key, &[name.to_owned()])?;
        let params = json!({
            "as": proof[0], "place": place, "verb": verb, "args": args, "call": name,
        });
        Ok(params.to_string())
    }

    /// What the lead's read named `name` says, when it is this lead's own read of this definition
    /// at this place, and the definition is on, not retired, shown in its newest version and names
    /// only models a turn can be run with: a boxed lead's kit may be for one model alone.
    fn sampled(&self, definition: &str, name: &str, reply: &Value) -> Option<Sampled> {
        let (place, fallback) = self.definition_places();
        match fallback {
            Some(home) => self.sampled_at(definition, name, reply, place, &[place, home]),
            None => self.sampled_at(definition, name, reply, place, &[place]),
        }
    }

    /// The receipt must name the exact call place. A definition saved at home may also be
    /// visible from a project room, but a read at home can only name home.
    fn sampled_at(
        &self,
        definition: &str,
        name: &str,
        reply: &Value,
        expected_call_place: Place,
        allowed_seen_places: &[Place],
    ) -> Option<Sampled> {
        #[derive(Deserialize)]
        struct Saved {
            name: String,
            model: String,
            when: String,
        }
        let result = &reply["result"];
        let (receipt, seen) = (&result["receipt"], &result["output"]);
        let read = result["answer"] == "done"
            && receipt["actor"] == json!({"kind": "Person", "id": self.lead})
            && receipt["verb"] == GET
            && receipt["place"] == json!(expected_call_place)
            && receipt["call"] == CallId::of(&[name.as_bytes()]).id().to_hex();
        let current = seen["made"]["definition"] == definition
            && allowed_seen_places
                .iter()
                .any(|place| seen["place"] == json!(place))
            && seen["on"] == true
            && seen["retired"] == false
            && seen["made"]["version"] == seen["newest"];
        if !read || !current {
            return None;
        }
        let version = u32::deserialize(&seen["newest"]).ok()?;
        let entries: Vec<ModelEntry> = Vec::<Saved>::deserialize(&seen["fields"]["model_entries"])
            .ok()?
            .into_iter()
            .map(|e| ModelEntry {
                name: e.name,
                when: e.when,
                args: ["--model".into(), e.model],
            })
            .collect();
        if !entries.is_empty() {
            validate_entries(&entries).ok()?;
        }
        if self.uses_box() {
            boxed_turn::attached(self, &entries).ok()?;
        }
        Some(Sampled {
            definition: definition.to_owned(),
            version,
            entries,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::entry_tests::write_private;
    use super::super::hold_defect_tests::Seat;
    use super::super::record::{Decision, Store, create_dir};
    use super::super::{HarnessHold, HarnessProtocol, LaneOf, READ, read_profile, time};
    use super::*;
    use core_base::hex;
    use core_base::register::Name;
    use core_base::{Id, Purpose};
    use core_rows::scope::{Axis, Place};
    use core_vault::ActBody;
    use proofs_host::native::{StandInDoor, any_challenge};
    use proofs_host::program::in_a_home_of_its_own;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, TestRunner};
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    fn id(tag: &str) -> String {
        Id::of(Purpose::new("clock.definition.test"), &[tag.as_bytes()]).to_hex()
    }

    fn entry(name: &str, model: &str) -> ModelEntry {
        ModelEntry {
            name: name.into(),
            when: format!("when {name}"),
            args: ["--model".into(), model.into()],
        }
    }

    /// What the others do between two lines at the door.
    #[derive(Clone, Copy, Debug)]
    enum Act {
        Nothing,
        Save,
        EraseTheNewest,
        Off,
        On,
        Retire,
        Hide,
    }

    /// One definition as the vault holds it; the model it names tells its version.
    #[derive(Clone, Copy, Debug)]
    struct State {
        version: u32,
        newest: u32,
        on: bool,
        retired: bool,
        shown: bool,
    }

    const FIRST: State = State {
        version: 1,
        newest: 1,
        on: true,
        retired: false,
        shown: true,
    };

    impl State {
        fn after(mut self, act: Act) -> State {
            match act {
                Act::Nothing => {}
                Act::Save => (self.newest, self.version) = (self.newest + 1, self.newest + 1),
                Act::EraseTheNewest => self.version = self.newest - 1,
                Act::Off => self.on = false,
                Act::On => self.on = true,
                Act::Retire => self.retired = true,
                Act::Hide => self.shown = false,
            }
            self
        }

        fn runs(self) -> bool {
            self.on && !self.retired && self.shown && self.version == self.newest
        }
    }

    fn refused(word: &str) -> Value {
        json!({"error": {"data": {"word": word}}})
    }

    /// The vault behind a door: the definition, one due wake, and every call it was told. What else
    /// a clock asks is refused.
    struct Vault {
        /// Whose lead and carrier it knows.
        seat: Profile,
        state: State,
        /// The next line of calls finds the first of these done.
        acts: Vec<Act>,
        /// The act the Gate asks the carrier to sign, and how often before it takes.
        frame: String,
        to_sign: usize,
        takes: u64,
        told: Vec<(String, String)>,
    }

    impl Vault {
        fn answer(&mut self, method: &str, params: &Value) -> Value {
            let result = match (method, params["calls"].as_array()) {
                ("beat", _) => json!({"beat": true}),
                ("status", _) => json!({"vault": self.seat.vault}),
                ("call", _) => return self.call(params),
                ("challenge", None) => any_challenge(),
                ("challenge", Some(names)) => {
                    json!({"challenges": vec![any_challenge(); names.len()]})
                }
                ("calls", Some(calls)) => {
                    let act = self.acts.pop().unwrap_or(Act::Nothing);
                    self.state = self.state.after(act);
                    let answers: Vec<_> = calls.iter().map(|call| self.call(call)).collect();
                    json!({"answers": answers})
                }
                ("acts_to_sign", _) => json!({"acts_raw": [self.frame]}),
                ("hand_signed_acts", _) => {
                    self.to_sign -= 1;
                    json!({})
                }
                _ => return refused("host.unknown_method"),
            };
            json!({"result": result})
        }

        fn call(&mut self, call: &Value) -> Value {
            let [Some(verb), Some(name)] = ["verb", "call"].map(|key| call[key].as_str()) else {
                return refused("host.door_not_the_owners_side");
            };
            self.told.push((verb.into(), name.into()));
            let (lead, carrier) = (self.seat.lead.clone(), self.seat.carrier.clone());
            let (actor, output) = match verb {
                GET if !self.state.shown => return refused("agentdef.no_such_definition"),
                GET => (lead, self.seen(&call["place"])),
                "talk.read.room" => (lead, json!({})),
                READ => (carrier, self.wake("due now: the reason", &Value::Null)),
                TAKE if self.to_sign > 0 => return refused(SIGN_THIS_FIRST),
                TAKE => {
                    self.takes += 1;
                    let entry = &call["args"]["expect_entry"];
                    (carrier, self.wake("taken: the reason", entry))
                }
                _ => return refused("gate.unknown_verb"),
            };
            let receipt = json!({
                "id": id("receipt"), "actor": {"kind": "Person", "id": actor}, "verb": verb,
                "place": call["place"], "call": CallId::of(&[name.as_bytes()]).id().to_hex(),
            });
            json!({"result": {"answer": "done", "receipt": receipt, "output": output}})
        }

        fn seen(&self, place: &Value) -> Value {
            let state = self.state;
            let model = format!("fixture-{}", state.version);
            let entries = json!([{"name": "plan", "model": model, "when": "Always"}]);
            let made = json!({"definition": id("definition"), "version": state.version});
            json!({
                "made": made, "newest": state.newest, "on": state.on, "retired": state.retired,
                "place": place, "fields": {"model_entries": entries},
            })
        }

        fn wake(&self, line: &str, entry: &Value) -> Value {
            let clock = json!({
                "gap_s": 1, "per_hour": 9, "deadline_s": 30, "stop_revision": "stop",
                "due_token": "due",
            });
            json!({
                "line": line, "taken": line.starts_with("taken"), "takes": self.takes, "rows": 1,
                "clock": clock, "entry": entry,
            })
        }
    }

    /// A clock's seat at the door of such a vault, its profile bound to the definition.
    struct Bound {
        seat: Seat,
        profile: Profile,
        vault: Arc<Mutex<Vault>>,
        _door: StandInDoor,
    }

    impl Bound {
        fn new() -> Bound {
            let seat = Seat::new("");
            let p = &seat.profile;
            let act = ActBody {
                vault: None,
                kind: Name::new("clock.test"),
                payload: Vec::new(),
                signer: OwnKey::open(&p.carrier_key).unwrap().public(),
                seq: 1,
                parents: Vec::new(),
                at: Default::default(),
                actor: None,
            };
            let vault = Arc::new(Mutex::new(Vault {
                seat: p.clone(),
                state: FIRST,
                acts: Vec::new(),
                frame: hex::encode(&postcard::to_allocvec(&act).unwrap()),
                to_sign: 0,
                takes: 0,
                told: Vec::new(),
            }));
            let behind = vault.clone();
            let door = StandInDoor::new(move |method, params| {
                behind.lock().unwrap().answer(method, params)
            });

            // What the seat has on disk names its own door, and is led to this one.
            let led_here = |file: &Path| -> Value {
                let at = door.door.canonicalize().unwrap();
                let [was, is] = [&p.seats, &at].map(|door| door.to_str().unwrap());
                let text = fs::read_to_string(file).unwrap().replace(was, is);
                serde_json::from_str(&text).unwrap()
            };
            let (kit, file) = (p.new.join(".mcp.json"), &seat.profile_path);
            write_private(&kit, &led_here(&kit).to_string(), 0o600);
            let mut bound = led_here(file);
            bound["definition"] = json!(id("definition"));
            let args = ["--model", "house-pine"];
            bound["entries"] = json!([{"name": "plan", "when": "Always", "args": args}]);
            write_private(file, &bound.to_string(), 0o600);
            Bound {
                profile: read_profile(file).unwrap(),
                seat,
                vault,
                _door: door,
            }
        }

        /// The same door before the first line of a new history.
        fn begin(&self, state: State, mut acts: Vec<Act>, to_sign: usize) {
            acts.reverse();
            let mut vault = self.vault.lock().unwrap();
            (vault.state, vault.acts, vault.to_sign) = (state, acts, to_sign);
            vault.takes = 0;
            vault.told.clear();
        }

        /// The journal of this profile's clock.
        fn store(&self) -> Store {
            let (p, root) = (
                &self.profile,
                self.seat.profile_path.with_file_name("clock"),
            );
            for dir in [&root, &root.join(&p.vault)] {
                create_dir(dir).unwrap();
            }
            Store::open_clock(&root, &p.vault, &p.place.world.to_hex(), &p.room).unwrap()
        }

        /// The same profile, boxed: a kit beside the lead's key, and its plugin for `model` alone.
        fn boxed(&self, model: &str) -> Profile {
            let p = Profile {
                harness_protocol: HarnessProtocol::Antigravity,
                ..self.profile.clone()
            };
            let (place, room, seats) = (json!(p.place).to_string(), &p.room, p.seats.display());
            let env = json!({
                "ONEIRON_DOOR": p.seats, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room,
                "ONEIRON_HARNESS": "antigravity", "ONEIRON_MODEL": model,
                "ONEIRON_REPLY_BUDGET": "8000",
            });
            let args = json!(["--as", p.lead_key, "mcp"]);
            let server = json!({"command": p.program, "args": args, "env": env});
            let config = json!({"mcpServers": {"oneiron": server}});
            let manifest = json!({"name": "oneiron-vault", "version": "1.0.0"});
            let kit = format!(
                "attached: the company P to the vault V: its lead is the person {} (an agent, the \
                 role member at the company's place), its key folder {} on A (its own); the \
                 company's room is {room}, the Owner is in it\n\
                 the company's place: {place}\n\
                 the company's door on A: {seats} (its seats)\n\
                 new/plugins/oneiron-vault/plugin.json:\n{manifest}\n\
                 new/plugins/oneiron-vault/mcp_config.json, for a harness on A here:\n{config}\n",
                p.lead,
                p.lead_key.display(),
            );
            let at = p.lead_key.with_file_name("attach-P.antigravity.txt");
            write_private(&at, &kit, 0o600);
            // A boxed kit takes no record that a group may write to, whatever the umask was.
            let record = p.lead_key.with_added_extension("made");
            write_private(&record, &fs::read_to_string(&record).unwrap(), 0o600);
            p
        }
    }

    fn an_act() -> impl Strategy<Value = Act> {
        prop_oneof![
            3 => Just(Act::Nothing),
            4 => Just(Act::Save),
            1 => Just(Act::EraseTheNewest),
            1 => Just(Act::Off),
            1 => Just(Act::On),
            1 => Just(Act::Retire),
            1 => Just(Act::Hide),
        ]
    }

    /// Runs the test `name` of this module in a process of its own. A turn is launched by a fork,
    /// whose child has for a moment every lock that another test holds; and a client keeps its end
    /// of a connection for a moment, so that many calls use up the files a process may open.
    fn apart(name: &str, test: fn()) {
        in_a_home_of_its_own(module_path!(), name, |_| test());
    }

    #[test]
    fn a_take_samples_the_definition_as_it_stands_on_its_own_line() {
        let name = "a_take_samples_the_definition_as_it_stands_on_its_own_line";
        apart(name, the_list_is_the_one_that_stood_at_the_take);
    }

    /// Whatever others do between the lines, and however often the Gate asks for a signature
    /// first: the list is the one that stood when the wake was taken, or there is none.
    fn the_list_is_the_one_that_stood_at_the_take() {
        let bound = Bound::new();
        let histories = (0..3usize, prop::collection::vec(an_act(), 4));
        let mut runner = TestRunner::new(Config {
            cases: 24,
            failure_persistence: None,
            ..Config::default()
        });
        let law = |(rounds, acts): (usize, Vec<Act>)| {
            bound.begin(FIRST, acts.clone(), rounds);
            let told = bound
                .profile
                .take_with_definition(&id("definition"), "take", Some("plan"));
            let (Reply::Done(wake, _), sampled) = told.unwrap() else {
                panic!("the wake is taken");
            };
            prop_assert!(wake.taken && wake.takes == 1);
            let done = acts[..=rounds].iter();
            let state = done.fold(FIRST, |state, act| state.after(*act));
            let wanted = state.runs().then(|| Sampled {
                definition: id("definition"),
                version: state.version,
                entries: vec![ModelEntry {
                    when: "Always".into(),
                    ..entry("plan", &format!("fixture-{}", state.version))
                }],
            });
            prop_assert_eq!(sampled, wanted);

            // Each line is the lead's own fresh read, then the same named take.
            let told = &bound.vault.lock().unwrap().told;
            prop_assert_eq!(told.len(), 2 * (rounds + 1));
            let mut reads = std::collections::BTreeSet::new();
            for line in told.chunks(2) {
                prop_assert!(line[0].0 == GET && reads.insert(&line[0].1));
                prop_assert_eq!(&line[1], &(TAKE.to_owned(), "take".to_owned()));
            }
            Ok(())
        };
        runner.run(&histories, law).unwrap();
    }

    #[test]
    fn a_definition_that_cannot_run_is_found_before_any_take() {
        let bound = Bound::new();
        let ready = bound.profile.lead_ready().unwrap();
        assert_eq!(ready.map(|own| own.version), Some(1));
        for act in [Act::EraseTheNewest, Act::Off, Act::Retire, Act::Hide] {
            bound.begin(FIRST.after(act), Vec::new(), 0);
            assert_eq!(bound.profile.lead_ready(), Err(InvalidProfile), "{act:?}");
        }
        let unbound = Profile {
            definition: None,
            ..bound.profile.clone()
        };
        assert_eq!(unbound.lead_ready(), Ok(None));
    }

    /// A boxed lead's kit may be for one model alone, and a turn with another never starts.
    #[test]
    fn a_boxed_lead_is_not_ready_for_a_model_its_kit_is_not_for() {
        let bound = Bound::new();
        let boxed = bound.boxed("fixture-1");
        let ready = boxed.lead_ready().unwrap();
        assert_eq!(ready.map(|own| own.version), Some(1));
        bound.begin(FIRST.after(Act::Save), Vec::new(), 0);
        assert_eq!(boxed.lead_ready(), Err(InvalidProfile));
    }

    /// An `antigravity` + `house` lead (`uses_box() == false`) with a bound definition skips the
    /// boxed kit's attachment check both at the world place and on a secondary room lane whose
    /// place is inside the world, while `antigravity` + `boxed` (`uses_box() == true`) still
    /// enforces it and rejects unattached models.
    #[test]
    fn antigravity_house_with_bound_definition_and_secondary_room_skips_boxed_attached() {
        let bound = Bound::new();
        let definition = id("definition");
        let models = [entry("plan", "fixture-1")];

        // (a) Single-room antigravity + house with a bound definition and no boxed kit/plugin.
        let house = Profile {
            harness_protocol: HarnessProtocol::Antigravity,
            harness_hold: HarnessHold::House,
            ..bound.profile.clone()
        };
        assert!(!house.uses_box());
        assert!(
            !house
                .lead_key
                .with_file_name("attach-P.antigravity.txt")
                .exists()
        );
        assert_eq!(boxed_turn::attached(&house, &models), Ok(()));
        let house_call = json!({"verb": GET, "call": "read-house", "place": house.place});
        let house_reply = bound.vault.lock().unwrap().call(&house_call);
        let house_sampled = house
            .sampled(&definition, "read-house", &house_reply)
            .expect("single-room antigravity+house sampled()");
        assert_eq!(house_sampled.version, 1);
        assert_eq!(house_sampled.entries.len(), 1);
        assert_eq!(house.lead_ready().unwrap(), Some(house_sampled.clone()));

        // (b) Secondary room lane under `rooms`: lane place is an inner place while
        // `lead-P.made` records the world place.
        let inner_place = Place {
            project: Axis::One(Id::of(
                Purpose::new("clock.definition.test"),
                &[b"secondary-project"],
            )),
            ..house.place
        };
        assert!(inner_place != house.place && inner_place.is_inside(&house.place));
        let secondary = Profile {
            room: id("secondary-room"),
            place: inner_place,
            lane_of: Some(LaneOf {
                room: house.room.clone(),
                new: house.new.clone(),
                place: house.place,
                all_worlds: false,
            }),
            ..house.clone()
        };
        assert!(!secondary.uses_box());
        assert_eq!(boxed_turn::attached(&secondary, &models), Ok(()));
        let secondary_call =
            json!({"verb": GET, "call": "read-secondary", "place": secondary.place});
        let secondary_reply = bound.vault.lock().unwrap().call(&secondary_call);
        let secondary_sampled = secondary
            .sampled(&definition, "read-secondary", &secondary_reply)
            .expect("secondary-room antigravity+house sampled()");
        assert_eq!(secondary_sampled.version, 1);
        assert_eq!(secondary_sampled.entries.len(), 1);
        assert_eq!(
            secondary.lead_ready().unwrap(),
            Some(secondary_sampled.clone())
        );
        let (Reply::Done(wake, _), taken_sampled) = secondary
            .take_with_definition(&definition, "take-secondary", Some("plan"))
            .unwrap()
        else {
            panic!("secondary-room wake should be taken");
        };
        assert!(wake.taken);
        assert_eq!(taken_sampled, Some(secondary_sampled));

        // (c) Contrast: antigravity + boxed (`uses_box() == true`) still enforces
        // `boxed_turn::attached()` and rejects both missing kits and unattached models.
        let boxed_unattached = Profile {
            harness_protocol: HarnessProtocol::Antigravity,
            harness_hold: HarnessHold::Boxed,
            ..bound.profile.clone()
        };
        assert!(boxed_unattached.uses_box());
        assert_eq!(
            boxed_turn::attached(&boxed_unattached, &models),
            Err(InvalidProfile)
        );
        assert_eq!(
            boxed_unattached.sampled(&definition, "read-house", &house_reply),
            None
        );

        let boxed = bound.boxed("fixture-1");
        assert!(boxed.uses_box());
        assert_eq!(boxed_turn::attached(&boxed, &models), Ok(()));
        assert_eq!(
            boxed.sampled(&definition, "read-house", &house_reply),
            Some(house_sampled)
        );
        assert_eq!(
            boxed_turn::attached(&boxed, &[entry("plan", "fixture-2")]),
            Err(InvalidProfile)
        );
        bound.begin(FIRST.after(Act::Save), Vec::new(), 0);
        let v2_call = json!({"verb": GET, "call": "read-v2", "place": boxed.place});
        let v2_reply = bound.vault.lock().unwrap().call(&v2_call);
        assert_eq!(boxed.sampled(&definition, "read-v2", &v2_reply), None);
        assert_eq!(boxed.lead_ready(), Err(InvalidProfile));
        assert_eq!(
            boxed_turn::attached(&secondary, &[entry("plan", "fixture-2")]),
            Ok(())
        );
        assert_eq!(
            secondary.lead_ready().unwrap().map(|own| own.version),
            Some(2)
        );
    }

    #[test]
    fn a_project_lane_can_see_its_home_definition_or_fall_back_to_a_home_read() {
        use super::super::lanes::lane_profile;

        let bound = Bound::new();
        let home = bound.profile.place;
        let project = |name| Place {
            project: Axis::One(proofs_host::seats::id(name)),
            ..home
        };
        let (room, third) = (project("room"), project("third"));
        let lane = serde_json::from_value(json!({"room": id("room"), "place": room})).unwrap();
        let mut p = lane_profile(&bound.profile, &lane, None);
        // The first read may see home. Only a non-done first read lets the taking line use
        // the second read, and that read must see home, not the room or any third place.
        for (local_seen, home_seen, ready, taken) in [
            (Some(home), third, true, true),
            (None, home, true, true),
            (None, room, false, false),
            (Some(third), third, false, false),
            (Some(third), home, true, false),
        ] {
            bound.begin(FIRST, vec![], 0);
            let vault = bound.vault.clone();
            let door = StandInDoor::new(move |method, params| {
                let mut answer = vault.lock().unwrap().answer(method, params);
                let show = |call: &Value, reply: &mut Value| {
                    if call["verb"] != GET {
                        return;
                    }
                    let seen = if call["place"] == json!(room) {
                        local_seen
                    } else {
                        Some(home_seen)
                    };
                    if let Some(place) = seen {
                        reply["result"]["output"]["place"] = json!(place);
                    } else {
                        *reply = refused("agentdef.no_such_definition");
                    }
                };
                if method == "calls" {
                    for (i, call) in params["calls"].as_array().unwrap().iter().enumerate() {
                        show(call, &mut answer["result"]["answers"][i]);
                    }
                } else if method == "call" {
                    show(params, &mut answer);
                }
                answer
            });
            p.seats = door.door.clone();
            let result = p.lead_ready();
            if ready {
                assert_eq!(result.unwrap().unwrap().version, 1);
            } else {
                assert_eq!(result, Err(InvalidProfile));
            }
            let (wake, sampled) = p
                .take_with_definition(&id("definition"), "take", None)
                .unwrap();
            assert!(matches!(wake, Reply::Done(w, _) if w.taken && w.takes == 1));
            assert_eq!(sampled.map(|s| s.version), taken.then_some(1));
            let heard = door.heard();
            let reads: Vec<_> = heard
                .iter()
                .filter(|(_, call)| call["verb"] == GET)
                .map(|(_, call)| call["place"].clone())
                .collect();
            if local_seen == Some(home) {
                assert_eq!(reads, [json!(room)]);
            } else {
                assert_eq!(reads, [json!(room), json!(home)]);
            }
            let (_, batch) = heard.iter().find(|(method, _)| method == "calls").unwrap();
            assert_eq!(batch["calls"][0]["place"], json!(room));
        }
    }

    #[test]
    fn a_cross_world_lane_reads_only_at_home_and_takes_only_in_the_room() {
        use super::super::lanes::lane_profile;

        let bound = Bound::new();
        let home = bound.profile.place;
        let room = Place::whole_world(proofs_host::seats::id("away"));
        let lane = serde_json::from_value(json!({"room": id("room"), "place": room})).unwrap();
        let p = lane_profile(&bound.profile, &lane, None);
        let definition = id("definition");
        let ready = p.lead_ready().unwrap().unwrap();
        let (wake, sampled) = p.take_with_definition(&definition, "take", None).unwrap();
        assert!(matches!(wake, Reply::Done(w, _) if w.taken));
        assert_eq!(sampled, Some(ready));
        let heard = bound._door.heard();
        let calls: Vec<_> = heard
            .iter()
            .filter(|(_, call)| call["verb"] == GET)
            .collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1["place"], json!(home));
        let (_, batch) = heard.iter().find(|(method, _)| method == "calls").unwrap();
        let line = batch["calls"].as_array().unwrap();
        assert_eq!(line.len(), 2);
        assert_eq!(line[0]["verb"], GET);
        assert_eq!(line[0]["place"], json!(home));
        assert_eq!(line[1]["verb"], TAKE);
        assert_eq!(line[1]["place"], json!(room));

        for act in [Act::Off, Act::Retire, Act::EraseTheNewest] {
            bound.begin(FIRST.after(act), vec![], 0);
            assert_eq!(p.lead_ready(), Err(InvalidProfile));
            let (_, sampled) = p.take_with_definition(&definition, "take", None).unwrap();
            assert_eq!(sampled, None);
        }
        bound.begin(FIRST, vec![], 0);
        let call = json!({"verb": GET, "call": "read", "place": home});
        let good = bound.vault.lock().unwrap().call(&call);
        for field in ["receipt", "output"] {
            let mut wrong = good.clone();
            wrong["result"][field]["place"] = json!(room);
            assert_eq!(p.sampled(&definition, "read", &wrong), None);
        }
    }

    /// Only the lead's own read of this definition at this place counts, and only its newest list.
    #[test]
    fn an_answer_to_anything_else_is_no_sample() {
        let bound = Bound::new();
        let (p, definition) = (&bound.profile, id("definition"));
        let call = json!({"verb": GET, "call": "read", "place": p.place});
        let good = bound.vault.lock().unwrap().call(&call);
        assert_eq!(p.sampled(&definition, "read", &good).unwrap().version, 1);
        assert_eq!(p.sampled(&definition, "another read", &good), None);
        assert_eq!(p.sampled(&id("another"), "read", &good), None);
        let row = |model: &str, when: &str| json!([{"name": "a", "model": model, "when": when}]);
        for (at, wrong) in [
            ("/answer", json!("held")),
            ("/receipt/actor/id", json!(p.carrier)),
            ("/receipt/verb", json!("agentdef.list")),
            ("/receipt/place/world", json!(id("another world"))),
            ("/output/place/world", json!(id("another world"))),
            ("/output/on", Value::Null),
            ("/output/retired", Value::Null),
            ("/output/newest", json!(2)),
            ("/output/fields/model_entries", Value::Null),
            ("/output/fields/model_entries", row("--model", "Always")),
            ("/output/fields/model_entries", row("two words", "Always")),
            ("/output/fields/model_entries", row("fixture", "two\nlines")),
        ] {
            let mut bad = good.clone();
            *bad["result"].pointer_mut(at).unwrap() = wrong;
            assert_eq!(p.sampled(&definition, "read", &bad), None, "{at}");
        }
        let mut none = good;
        none["result"]["output"]["fields"]["model_entries"] = json!([]);
        let none = p.sampled(&definition, "read", &none).unwrap();
        assert!(none.entries.is_empty());
    }

    /// The wake is spent, and what it should run from is not known: it is kept as stopped, no
    /// child is started, and the profile's list does not stand in.
    #[test]
    fn a_win_without_its_definition_is_stopped_before_it_runs() {
        let bound = Bound::new();
        let (p, mut store) = (&bound.profile, bound.store());
        let due = p.read(false).unwrap().unwrap();
        let (c, req) = (due.live().unwrap(), due.request(p, false).unwrap());
        assert_eq!(store.admit(&req, time().unwrap()).unwrap(), Decision::Admit);
        let Reply::Done(won, receipt) = p.wake(TAKE, &req.call, None).unwrap() else {
            panic!("the wake is taken");
        };
        let at = Path::new("profile");
        p.winner_with(at, &mut store, &req, c, won, receipt, None, None)
            .unwrap();
        let kinds: Vec<_> = store.events().iter().map(|e| &e["kind"]).collect();
        assert_eq!(kinds, ["intent", "won", "end"]);
        assert_eq!(store.events()[2]["outcome"], "stopped-before-run");
    }

    #[test]
    fn a_held_input_runs_again_from_the_definition_alone() {
        let name = "a_held_input_runs_again_from_the_definition_alone";
        apart(name, the_definition_alone_runs_it_again);
    }

    /// An input whose provider had no capacity stays held while its lead's definition is off,
    /// whatever the profile lists. Then it runs from the newest list of the definition, with no
    /// second take.
    fn the_definition_alone_runs_it_again() {
        let bound = Bound::new();
        let (p, mut store) = (&bound.profile, bound.store());
        let first = p.lead_ready().unwrap();
        let first = resolve(first.as_ref(), p.entries.as_deref(), Some("plan".into())).start;
        assert_eq!(first.model.as_deref(), Some("fixture-1"));
        let req = p.read(false).unwrap().unwrap().request(p, false).unwrap();
        let (session, now) = (&req.session, || time().unwrap());
        let control = Some(("stop", 30));
        let admitted = store.admit_with(&req, now(), control).unwrap();
        assert_eq!(admitted, Decision::Admit);
        store.won(session, 1, &id("receipt"), "the reason").unwrap();
        store.start_with(session, now(), &first).unwrap();
        store.refuse(session, None, 5, now().wall_ms + 1).unwrap();

        let refused = store.events().len();
        let mut tick = || {
            let due = p.read(false).unwrap().unwrap();

            let result = p.tick(Path::new("profile"), &mut store, due);
            let rows = store.events()[refused..].to_vec();
            (result, rows)
        };
        bound.begin(FIRST.after(Act::Save).after(Act::Off), Vec::new(), 0);
        assert_eq!(tick(), (Ok(()), vec![]));
        bound.begin(FIRST.after(Act::Save), Vec::new(), 0);
        // A slow tick can miss its second. Retry until admission.
        let (result, ran) = (0..10)
            .map(|_| tick())
            .find_map(|(result, rows)| {
                if let Some(start) = rows.iter().position(|e| e["kind"] == "retry") {
                    return Some((result, rows[start..].to_vec()));
                }
                result.unwrap();
                None
            })
            .expect("the input retries");
        let kinds: Vec<_> = ran.iter().map(|e| &e["kind"]).collect();
        assert_eq!(bound.vault.lock().unwrap().takes, 0);
        if cfg!(target_os = "macos") {
            assert_eq!(result, Err(Unavailable));
            assert_eq!(kinds, ["retry", "end"]);
            assert_eq!(ran[1]["outcome"], "stopped-before-run");
            return;
        }
        result.unwrap();
        assert_eq!(kinds, ["retry", "start", "end"]);
        let want = json!({
            "requested": "plan", "entry": "plan", "model": "fixture-2", "default_reason": null,
            "source": "definition", "definition": id("definition"), "definition_version": 2,
        });
        for (key, value) in want.as_object().unwrap() {
            assert_eq!(&ran[1][key], value, "{key}");
        }
    }

    /// At least `least` rows, each name with a model of the list `of` alone.
    fn a_list(of: &'static str, least: usize) -> impl Strategy<Value = Vec<ModelEntry>> {
        let model = move |at: usize| entry(["plan", "run", "amber"][at], &format!("{of}-{at}"));
        prop::collection::vec((0..3usize).prop_map(model), least..4)
    }

    fn asked() -> impl Strategy<Value = Option<String>> {
        let names = prop::sample::select(vec!["", "plan", "run", "house"]);
        prop::option::of(names.prop_map(str::to_owned))
    }

    fn version(of: &str, version: u32, entries: Option<Vec<ModelEntry>>) -> Option<Sampled> {
        entries.map(|entries| Sampled {
            definition: id(of),
            version,
            entries,
        })
    }

    proptest! {
        /// One whole list, never a row or a line of another: the definition's when it names any
        /// model, else the profile's, else none.
        #[test]
        fn a_win_runs_from_one_whole_list(
            own in prop::option::of(a_list("own", 0)),
            house in prop::option::of(a_list("house", 1)),
            asked in asked(),
        ) {
            let sampled = version("definition", 7, own);
            let got = resolve(sampled.as_ref(), house.as_deref(), asked.clone());
            let own = sampled.map(|s| s.entries).filter(|list| !list.is_empty());
            let (source, list) = match (&own, &house) {
                (Some(list), _) => (Source::Definition, Some(list)),
                (None, Some(list)) => (Source::Profile, Some(list)),
                (None, None) => (Source::Legacy, None),
            };
            let alone = resolve_entry(list.map(Vec::as_slice), asked);
            prop_assert_eq!(got.start.source, source);
            prop_assert_eq!(got.start.entry, alone.start.entry);
            prop_assert_eq!(got.start.model, alone.start.model);
            prop_assert_eq!(got.start.default_reason, alone.start.default_reason);
            prop_assert_eq!(got.opening_lines, alone.opening_lines);
        }

        /// An input that runs again chooses as a new one would from the list that stands now, but
        /// that the entry it was started with stays while the very list it came from names it.
        #[test]
        fn a_held_input_keeps_an_entry_of_its_own_list(
            (was, house_was) in (prop::option::of(a_list("own", 0)), a_list("house", 1)),
            (is, house_is) in (prop::option::of(a_list("own-2", 0)), a_list("house-2", 1)),
            rebound in any::<bool>(),
            asked in asked(),
        ) {
            let before = version("definition", 1, was);
            let now = version(if rebound { "another" } else { "definition" }, 2, is);
            let first = resolve(before.as_ref(), Some(&house_was), asked.clone()).start;
            let new = resolve(now.as_ref(), Some(&house_is), asked).start;
            let again = resolve_again(now.as_ref(), Some(&house_is), &first).start;

            let own = first.source == Source::Definition;
            let same_list = first.source == new.source && !(own && rebound);
            let own = now.map(|s| s.entries).filter(|list| !list.is_empty());
            let list = own.unwrap_or(house_is);
            let row = list.iter().find(|row| Some(&row.name) == first.entry.as_ref());
            let Some(row) = row.filter(|_| same_list) else {
                prop_assert_eq!(again, new);
                return Ok(());
            };
            prop_assert_eq!(again.entry.as_ref(), Some(&row.name));
            prop_assert_eq!(again.model.as_ref(), Some(&row.args[1]));
            prop_assert_eq!(again.source, new.source);
            prop_assert_eq!(again.definition_version, new.definition_version);
        }
    }
}
