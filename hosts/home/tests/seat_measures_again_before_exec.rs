//! A launch must still fit at release. Only the kernel text and the service manager
//! are controlled. Both journals, real keyed doors and the normal host loop stay in play.

#[path = "local_job/mod.rs"]
mod local_job;

use core_gate::core_body::part_b::checkin::{Mode, Subject, Whom};
use core_gate::meter::Stage as MeterStage;
use core_gate::tick::TickBudget;
use core_gate::types::CallId;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value as SettingValue};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey, View};
use host_home::linked::linked;
use host_job_unit::{Backend, Cause, Error as UnitError, JobControl, Observation, Plan};
use host_node::outside::job_journal::{self, Record, State as JournalState};
use host_node::outside::local_scope::measure::Node;
use host_node::outside::local_scope::{self, LocalScope};
use pack_gpu_jobs::fleet::admission::READER_BOUND;
use pack_gpu_jobs::fleet::snapshot::{Sample, Snapshot};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{fleet, keys as gpu_keys, verbs as gpu_verbs, words as gpu_words};
use pack_notes::forms as note_forms;

use proofs_host::program::{Home, Seat, read, text};
use proofs_host::seats::{Served, Unit as ServiceUnit};
use proofs_host::{decode, done, frame};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const WORKER_ACCOUNT: &str = "worker-acct";
const LINE_CAP: u64 = 10_000;

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.seat_measures"), &[label.as_bytes()])
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The kernel's files this node reads its load from. Every other window, the `full` line and the
/// memory that is merely free say something else, so a reader of the wrong figure shows.
#[derive(Clone)]
struct Kernel {
    root: PathBuf,
}

impl Kernel {
    fn quiet(root: PathBuf) -> Self {
        fs::create_dir_all(root.join("pressure")).expect("the pressure folder");
        fs::write(root.join("loadavg"), "26.5 26.95 28.63 3/912 77\n").expect("loadavg");
        let kernel = Self { root };
        kernel.stalled("16.73");
        kernel.available(116_645_408);
        kernel
    }

    fn node(&self) -> Node {
        Node::at(&self.root)
    }

    /// The five-minute share of time stalled on I/O; the CPU and the memory stay below it.
    fn stalled(&self, io: &str) {
        for (part, avg300) in [("cpu", "4.01"), ("memory", "0.00"), ("io", io)] {
            let text = format!(
                "some avg10=99.00 avg60=98.00 avg300={avg300} total=5\n\
                 full avg10=97.00 avg60=96.00 avg300=95.00 total=4\n"
            );
            fs::write(self.root.join("pressure").join(part), text).expect("a pressure file");
        }
    }

    fn available(&self, kib: u64) {
        let text = format!(
            "MemTotal:       131989244 kB\nMemFree:            1024 kB\nMemAvailable:   {kib} kB\n"
        );
        fs::write(self.root.join("meminfo"), text).expect("meminfo");
    }
}

type Once = Box<dyn FnOnce() + Send>;

/// The controlled service manager: it notes every step and runs nothing.
#[derive(Default)]
struct ControlledBackend {
    steps: Mutex<Vec<(Id, &'static str)>>,
    unit: ServiceUnit,
    /// What happens to the node while the next unit is prepared.
    while_arming: Mutex<Option<Once>>,
    /// While set, `disarm` cannot tell whether the unit is gone.
    in_doubt: Mutex<bool>,
}

impl ControlledBackend {
    fn note(&self, plan: &Plan, step: &'static str) {
        locked(&self.steps).push((plan.request.key, step));
    }

    fn steps_of(&self, key: Id) -> Vec<&'static str> {
        let steps = locked(&self.steps);
        steps
            .iter()
            .filter(|(of, _)| *of == key)
            .map(|(_, step)| *step)
            .collect()
    }

    fn execs(&self, key: Id) -> usize {
        self.steps_of(key)
            .iter()
            .filter(|step| **step == "exec")
            .count()
    }
}

impl Backend for ControlledBackend {
    fn isolate(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "isolate");
        Ok(())
    }

    fn arm(&self, plan: &Plan, _: &Path) -> Result<(), UnitError> {
        self.note(plan, "arm");
        if let Some(happens) = locked(&self.while_arming).take() {
            happens();
        }
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "exec");
        self.unit.exec(plan)
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        if self.execs(plan.request.key) == 0 {
            return Ok(Observation::Unknown);
        }
        self.unit.observe(plan)
    }

    fn stop(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "stop");
        Ok(())
    }

    fn disarm(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "disarm");
        if *locked(&self.in_doubt) {
            return Err(UnitError::Unknown);
        }
        Ok(())
    }
}

struct Rig {
    home: Served,
    scope: LocalScope,
    reading: Arc<Mutex<Option<(LocalScope, Node)>>>,
    kernel: Kernel,
    backend: Arc<ControlledBackend>,
    lead: Seat,
    carrier: Seat,
    grant: Id,
    asked: u32,
}

impl Rig {
    fn open() -> Self {
        let backend = Arc::new(ControlledBackend::default());
        let reading: Arc<Mutex<Option<(LocalScope, Node)>>> = Arc::default();
        let mut home = {
            let (chosen, backend) = (reading.clone(), backend.clone());
            Served::changed(
                linked,
                "talk notes tasks budget gpu linux-scope",
                move |opening| {
                    if let Some((scope, node)) = locked(&chosen).clone() {
                        local_scope::install_measured(opening, scope, backend.clone(), node)
                            .unwrap();
                    }
                },
            )
        };
        let kernel = Kernel::quiet(home.file("kernel"));
        let mut scope = LocalScope {
            machine: read(&home.status["machine"]),
            place: read(&home.place),
            room: test_id("unassigned-room"),
            lead: test_id("unassigned-lead"),
            line: test_id("unassigned-line"),
            mirror: home.file("mirror"),
            state: home.file("state"),
            scratch: home.file("scratch"),
            account: WORKER_ACCOUNT.into(),
            unit: Name::new("second"),
        };
        local_job::prepare(&scope);
        *locked(&reading) = Some((scope.clone(), kernel.node()));
        home.reopen();
        home.never_ask();
        for key in [gpu_keys::LOOP_PLACE_EVERY, gpu_keys::LOOP_SERVE_EVERY] {
            home.set(key.as_str(), json!(every(50)));
        }

        let lead = home.seat("alice");
        let carrier = home.seat("carrier");
        scope.lead = read(&lead.id);
        scope.room = read(&home.room(&[&lead, &carrier]));
        home.wake_limits_with_deadline(1, 60, 300);
        home.wakes("resumed");
        let line = home.opens_line("ComputeSeconds", "second", LINE_CAP);
        scope.line = read(&line);
        let gpu = json!(pack_holder(&pack_gpu_jobs::PACK));
        let machine = json!(Holder::machine(scope.machine));
        let gpu_grant = home.give(gpu.clone(), &["tasks.get", "tasks.brief", "memory.read"]);
        let grant = home.grant_of(
            &lead,
            "memory.read tasks.get tasks.brief tasks.dispatch notes.create gpu.workload.pin \
             gpu.order.authorize gpu.order.read gpu.order.by_key gpu.order.bound gpu.order.cancel",
            json!({(text(&line)):LINE_CAP}),
        );
        let carrier_grant = home.grant_of(
            &carrier,
            "memory.read tasks.get tasks.brief gpu.order.place_bound gpu.order.bound",
            json!({}),
        );
        let machine_grant = home.give(machine.clone(), &[fleet::REPORT.as_str()]);
        let shown = home.owner("grant.show", Value::Null);
        for (holder, id) in [
            (gpu, &gpu_grant),
            (lead.holder(), &grant),
            (carrier.holder(), &carrier_grant),
            (machine, &machine_grant),
        ] {
            assert!(
                shown["grants"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|pair| pair[0]["holder"] == holder
                        && pair[0]["id"] == id.as_str()
                        && pair[1] == "Standing"),
                "no standing grant {id} for {holder}"
            );
        }
        home.set_machine(
            gpu_keys::SCOPE_FILLED_BY.as_str(),
            json!({"Text":"linux-scope"}),
        );
        home.set_machine(gpu_keys::MACHINE_EXECUTION.as_str(), json!({"Name":"on"}));
        *locked(&reading) = Some((scope.clone(), kernel.node()));
        home.reopen();
        let limits = [None, Some(&lead)]
            .map(|who| home.limit_on(["linux-scope", "ComputeSeconds", "second"], who, LINE_CAP));
        home.sign("home-policy", limits.into());
        home.stop();
        Self {
            home,
            scope,
            reading,
            kernel,
            backend,
            lead,
            carrier,
            grant: read(&json!(grant)),
            asked: 0,
        }
    }

    fn reopen(&mut self, node: Node) {
        *locked(&self.reading) = Some((self.scope.clone(), node));
        self.home.reopen();
        self.home.stop();
    }

    fn at_the_door<T>(&mut self, f: impl FnOnce(&Self) -> T) -> T {
        self.home.serve();
        let result = f(self);
        self.home.stop();
        result
    }

    fn tick(&mut self, ms: u64) {
        self.home.machine.later(ms);
        self.home.stop().tick(TickBudget::default());
    }

    fn until<T>(
        &mut self,
        ms: u64,
        most: usize,
        what: &str,
        mut found: impl FnMut(&mut Self) -> Option<T>,
    ) -> T {
        for _ in 0..most {
            if let Some(answer) = found(self) {
                return answer;
            }
            self.tick(ms);
        }
        panic!("never in {most} ticks of {ms} ms: {what}");
    }

    fn row<T: serde::Serialize + DeserializeOwned>(&mut self, kind: Name) -> Option<(Id, T)> {
        let key = RowKey::by_id(kind, self.scope.machine);
        let row = self.home.stop().gate().store_snapshot().get(&key)?;
        Some((row.stamp.who, row.read_in_form().expect("a stored reading")))
    }

    /// The published reading, once one was taken at `since` or later.
    fn published(&mut self, since: u64) -> Snapshot {
        self.until(1_000, 95, "a published reading", |rig| {
            let (_, head) = rig.row::<Snapshot>(fleet::HEAD)?;
            (head.stamp.at.0 >= since).then_some(head)
        })
    }

    fn order(&mut self, tag: &str, cutoff_ms: u64) -> Id {
        self.at_the_door(|rig| {
            let home = &rig.home;
            let task = home.task(&home.place, tag, None, json!({}));
            let args = json!({"gives":[{"task":task,"to":rig.carrier.id}]});
            let _: Value = as_seat(home, &rig.lead, pack_tasks::verbs::DISPATCH, args);
            let assignment = read(&home.dispatched(&rig.lead, &task));
            let until = home.machine.now() + cutoff_ms + 600_000;
            let job = local_job::Job {
                scope: &rig.scope,
                ticket: test_id(&format!("ticket-{tag}")),
                grant: rig.grant,
                carrier: read(&rig.carrier.id),
                label: tag,
                cutoff_ms,
                wait_until: Moment(until),
                deadline: Moment(until + cutoff_ms),
            };
            let note: note_forms::Created =
                as_seat(home, &rig.lead, pack_notes::verbs::CREATE, job.note());
            let workload = as_seat(home, &rig.lead, gpu_verbs::WORKLOAD_PIN, local_job::pin());
            let ticket = job.ticket_for(assignment, note.note, workload);
            let auth: Id = as_seat(home, &rig.lead, gpu_verbs::ORDER_AUTHORIZE, ticket);
            assert_eq!(auth, job.ticket);
            let redemption = Redemption {
                ticket: auth,
                request: note.note,
                expected: None,
            };
            let placed: OrderOutcome =
                as_seat(home, &rig.carrier, gpu_verbs::ORDER_PLACE_BOUND, redemption);
            placed.order
        })
    }

    // Use the machine key directly so no tick can pass between a reading and a change of policy.
    fn owner(&mut self, label: &str, verb: Name, args: Vec<u8>) -> Vec<u8> {
        self.asked += 1;
        let call = CallId(test_id(&format!("{label}-{}", self.asked)));
        let answer = self.home.stop().call_with_this_machines_key(
            call,
            verb.clone(),
            frame(args),
            self.scope.place,
        );
        done(answer.expect("the Owner's key"), &verb).0
    }

    fn read(&mut self, order: Id) -> OrderSeen {
        let args = postcard::to_allocvec(&OrderRef { order }).unwrap();
        decode(&self.owner("read", gpu_verbs::ORDER_READ, args))
    }

    fn attempt(&mut self, order: Id, n: u16) -> Option<AttemptRow> {
        self.read(order)
            .attempts
            .into_iter()
            .find(|(of, _)| *of == n)
            .map(|(_, row)| row)
    }

    fn stage(&mut self, key: Id) -> Option<MeterStage> {
        self.home
            .stop()
            .read_metered(key)
            .unwrap()
            .map(|reading| reading.stage)
    }

    /// Ticks until the `n`th try of `order` runs, and answers its key.
    fn running(&mut self, order: Id, n: u16, ms: u64, most: usize) -> Id {
        self.until(ms, most, "a running unit", |rig| {
            let row = rig.attempt(order, n)?;
            (row.phase == AttemptPhase::Running).then_some(row.key)
        })
    }

    /// A new order whose launch is written down and held for its amount, and not sent yet.
    fn asked_not_sent(&mut self, tag: &str) -> (Id, Id) {
        let order = self.order(tag, 300_000);
        let key = attempt_key(order, 1);
        self.until(100, 60, "a launch written and not sent", |rig| {
            (rig.stage(key) == Some(MeterStage::Intended)).then_some(())
        });
        assert!(self.backend.steps_of(key).is_empty());
        (order, key)
    }

    fn journalled(&self, key: Id) -> Option<Record> {
        let journal = self.scope.state.join("journal");
        job_journal::committed(&journal, key).expect("the job journal")
    }

    /// The whole of a refusal at the release: the order hears `word`, nothing ran, the amount is
    /// given back in full, the key is closed with its one end, and `live` runs on untouched.
    fn barred(&mut self, order: Id, key: Id, word: &Name, live: (Id, Id)) {
        let end = self.until(200, 100, "a refused start", |rig| {
            rig.attempt(order, 1)?.end
        });
        let refused = End {
            cause: word.clone(),
            occupied_ms: 0,
            exit: None,
            checkpoint: None,
        };
        assert_eq!(end, refused);
        assert_eq!(self.backend.execs(key), 0, "{word}: nothing ran");
        self.until(1_000, 60, "the amount given back", |rig| {
            (rig.stage(key) == Some(MeterStage::Settled)).then_some(())
        });
        let record = self.journalled(key).expect("the refused job's record");
        assert_eq!((record.state, record.lease), (JournalState::Closed, None));
        let units = JobControl::open(&self.scope.state.join("units")).expect("the units");
        let end = units.end(key).expect("the unit journal").expect("one end");
        assert_eq!((end.cause, end.empty), (Cause::Barred, end.start));
        assert_eq!(units.barred(key).expect("the word").as_ref(), Some(word));

        let (live_order, live_key) = live;
        let row = self.attempt(live_order, 1).expect("the live try");
        assert_eq!((row.phase, row.end), (AttemptPhase::Running, None));
        let record = self.journalled(live_key).expect("the live job's record");
        assert_eq!(record.state, JournalState::Running);
        assert_eq!(record.lease, Some(live_key));
        let steps = self.backend.steps_of(live_key);
        assert_eq!(steps, ["isolate", "arm", "exec"], "never stopped");
        assert_eq!(self.held(), 3_000, "only the live job's amount is held");
    }

    fn held(&mut self) -> u64 {
        self.at_the_door(|rig| {
            read(&rig.home.owner("line.read", json!({"line":rig.scope.line}))["held"])
        })
    }

    /// The refused order is not lost: once the node is quiet its next try runs, once.
    fn runs_after_all(&mut self, order: Id) {
        let again = self.running(order, 2, 1_000, 200);
        assert_eq!(again, attempt_key(order, 2));
        assert_eq!(self.backend.execs(again), 1);
        assert_eq!(self.backend.execs(attempt_key(order, 1)), 0);
        self.backend.unit.end(again, Cause::Exited, Some(0), 1_000);
        self.until(1_000, 60, "the second try's end", |rig| {
            rig.attempt(order, 2)?.end
        });
        self.until(1_000, 60, "its amount settled", |rig| {
            (rig.stage(again) == Some(MeterStage::Settled)).then_some(())
        });
        let since = self.home.machine.now();
        self.published(since);
    }

    fn mark(&mut self, key: Name, value: i64) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Machine(self.scope.machine),
            value: SettingValue::Int(value),
        };
        let verb = Name::new("setting.set");
        let text = json!(slot).to_string();
        let args = self.home.stop().forms().args(&verb, &text, None);
        self.owner("mark", verb, args.expect("a known verb").expect("a slot"));
    }
}

fn as_seat<T: DeserializeOwned>(
    home: &Home,
    seat: &Seat,
    verb: Name,
    args: impl serde::Serialize,
) -> T {
    let done = home.act(seat, verb.as_str(), json!(args));
    assert_eq!(done["receipt"]["actor"], seat.holder(), "{verb}: {done}");
    read(&done["output"])
}

fn launches(home: &Home, mode: Mode) {
    home.mode(
        Subject::Effect(Name::new("linux-scope.host.launch")),
        Whom::Everyone,
        mode,
    );
}

fn open_asks(home: &Home) -> Vec<Value> {
    read(&home.owner("checkin.open_asks", Value::Null))
}

fn attempt_key(order: Id, n: u16) -> Id {
    let purpose = pack_gpu_jobs::purposes::ATTEMPT_KEY;
    Id::of(purpose, &[order.as_bytes(), &n.to_be_bytes()])
}

fn every(ms: u64) -> SettingValue {
    Trigger::Every {
        period_ms: ms,
        first: None,
    }
    .to_value()
}

#[test]
fn normal_service_reports_real_units() {
    let mut rig = Rig::open();
    let machine = rig.scope.machine;

    // The machine itself reports, and the pack's own job publishes what it read: the worst of the
    // three five-minute shares in thousandths rounded up, memory in MiB of one reading.
    let head = rig.published(0);
    let (reporter, told) = rig.row::<Sample>(fleet::PENDING).expect("the report");
    assert_eq!((reporter, &told.stamp), (machine, &head.stamp));
    assert_eq!(head.load.pressure, Some(168));
    assert_eq!(head.load.load_milli, Some(26_500));
    let ram = head.load.ram.as_ref().expect("a memory reading");
    assert_eq!((ram.total, ram.free, ram.leased), (128_895, 113_911, 0));
    assert!(head.load.running.is_empty());

    // The offer says that this scope measures, so the pack asks for a reading before every order.

    let (seen, offers): (Value, Vec<MachineSeen>) = rig.at_the_door(|rig| {
        let page = json!((machine, 0, 8));
        (
            rig.home.owner(fleet::INVENTORY.as_str(), page),
            read(
                &rig.home
                    .owner(gpu_verbs::MACHINE_LIST.as_str(), Value::Null),
            ),
        )
    });
    assert_eq!(seen["load"]["pressure"], 168, "{seen}");
    let offer = offers.iter().find(|seen| seen.machine == machine);
    let bounds = &offer.expect("this machine's offer").offer.facts.bounds;
    assert!(bounds.contains(&READER_BOUND), "{bounds:?}");

    // Work passes on that reading, and the next one carries the live key beside what the kernel
    // says: the booked memory is told apart, not taken off a second time.
    let first = rig.order("first", 3_000_000);
    let live = rig.running(first, 1, 100, 60);
    let since = rig.home.machine.now();
    rig.kernel.available(116_000_000);
    let head = rig.published(since);
    let ram = head.load.ram.as_ref().expect("a memory reading");
    assert_eq!((ram.total, ram.free, ram.leased), (128_895, 113_281, 64));
    let running: Vec<Id> = head.load.running.iter().map(|(key, _)| *key).collect();
    assert_eq!(running, [live]);

    // At the pack's own cadence the two loops and the publishing job share every tick, and the
    // loops come first. Readings go on being published and work goes on passing.

    rig.at_the_door(|rig| {
        for key in [
            gpu_keys::LOOP_PLACE_EVERY,
            gpu_keys::LOOP_SERVE_EVERY,
            fleet::EVERY,
        ] {
            for ms in [31_000, 30_000] {
                rig.home.set(key.as_str(), json!(every(ms)));
            }
        }
    });
    for tag in ["second", "third"] {
        let order = rig.order(tag, 60_000);
        let key = rig.running(order, 1, 1_000, 100);
        assert_eq!(rig.backend.execs(key), 1);
        rig.backend.unit.end(key, Cause::Exited, Some(0), 1_000);
        let since = rig.home.machine.now();
        rig.published(since);
    }

    // The program's own reader says what this kernel says. The closed host's last head may carry
    // this very moment, so the clock moves on: a head from here on is the reopened host's.
    rig.reopen(Node::proc());
    rig.home.machine.later(1);
    let since = rig.home.machine.now();
    let head = rig.published(since);

    match fs::read_to_string("/proc/meminfo") {
        Ok(kernel) => {
            let total = kernel
                .lines()
                .find_map(|line| line.strip_prefix("MemTotal:"));
            let total =
                total.and_then(|rest| rest.split_ascii_whitespace().next()?.parse::<u64>().ok());
            let ram = head.load.ram.expect("this kernel's memory");
            assert_eq!(Some(ram.total), total.map(|kib| kib / 1024));
            assert!(ram.free > 0 && ram.free <= ram.total);
        }
        Err(error)
            if !cfg!(target_os = "linux") && error.kind() == std::io::ErrorKind::NotFound =>
        {
            assert!(head.load.ram.is_none());
            assert!(head.load.unheld_mib.is_none());
        }
        Err(error) => panic!("kernel memory: {error}"),
    }
    let stalls = fs::read_to_string("/proc/pressure/io").is_ok();
    assert_eq!(head.load.pressure.is_some(), stalls);
    assert!(head.load.pressure.is_none_or(|share| share <= 1_000));
    rig.home.close();
}

#[test]
fn late_pressure_bars_release() {
    let mut rig = Rig::open();
    // The Owner's marks: with none set, no reading bars a start.
    rig.mark(gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE, 900);
    rig.mark(gpu_keys::MACHINE_FREE_FLOOR_PERMILLE, 100);
    let kernel = rig.kernel.clone();
    rig.published(0);
    let first = rig.order("live", 3_000_000);
    let live = (first, rig.running(first, 1, 100, 60));

    // The pressure rises after the pack asked and before the host is told: nothing is prepared.
    let (order, key) = rig.asked_not_sent("late");
    let rose = rig.home.machine.now();
    kernel.stalled("90.01");
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    assert_eq!(rig.backend.steps_of(key), ["disarm"]);
    // The issuer hears of it at once, and the live key is still in the reading.
    let head = rig.published(rose);
    assert_eq!(head.load.pressure, Some(901));
    assert!(head.load.running.iter().any(|(of, _)| *of == live.1));
    // At the mark itself work passes.
    kernel.stalled("90.00");
    rig.runs_after_all(order);
    kernel.stalled("16.73");

    // It rises while the unit is prepared: armed, measured again, taken back.
    let (order, key) = rig.asked_not_sent("while-prepared");
    let rises = kernel.clone();
    let rise: Once = Box::new(move || rises.stalled("95.00"));
    *locked(&rig.backend.while_arming) = Some(rise);
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    assert_eq!(rig.backend.steps_of(key), ["isolate", "arm", "disarm"]);
    kernel.stalled("16.73");
    rig.runs_after_all(order);

    // The host cannot tell at first that the armed unit is gone: the key stays booked, never lost
    // and never run, until it can.
    let (order, key) = rig.asked_not_sent("cannot-tell");
    let falls = kernel.clone();
    let fall: Once = Box::new(move || falls.available(13_000_000));
    *locked(&rig.backend.while_arming) = Some(fall);
    *locked(&rig.backend.in_doubt) = true;
    rig.until(100, 10, "a unit in doubt", |rig| rig.journalled(key));
    for _ in 0..5 {
        let record = rig.journalled(key).expect("the job in doubt");
        let booked = (record.state, record.lease);
        assert_eq!(booked, (JournalState::Uncertain, Some(key)));
        rig.tick(200);
    }
    *locked(&rig.backend.in_doubt) = false;
    rig.barred(order, key, &gpu_words::FREE_MEMORY_LOW, live);
    let steps = rig.backend.steps_of(key);
    assert_eq!(steps[..2], ["isolate", "arm"]);
    assert!(steps[2..].iter().all(|step| *step == "disarm"), "{steps:?}");
    kernel.available(116_645_408);
    rig.runs_after_all(order);

    // A launch held over a stop of the host is measured for when it is taken up again.
    let (order, key) = rig.asked_not_sent("held");
    kernel.stalled("100.00");
    rig.reopen(kernel.node());
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    kernel.stalled("16.73");
    rig.runs_after_all(order);

    // A launch held for the Owner's go passed the pack's own check before it waited. It is measured
    // for when the go resumes it.

    rig.at_the_door(|rig| launches(&rig.home, Mode::AlwaysAsk));
    let order = rig.order("resumed", 300_000);
    let key = attempt_key(order, 1);
    rig.until(100, 60, "a launch held for the Owner's go", |rig| {
        rig.at_the_door(|rig| (!open_asks(&rig.home).is_empty()).then_some(()))
    });
    assert!(rig.backend.steps_of(key).is_empty());
    kernel.stalled("100.00");
    rig.at_the_door(|rig| {
        launches(&rig.home, Mode::NeverAsk);
        rig.home.confirm_the_open_ask();
    });
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    kernel.stalled("16.73");
    rig.runs_after_all(order);

    // The mark is the one that stands on this machine at the release, not the one of the asking.
    let (order, key) = rig.asked_not_sent("stricter-mark");
    rig.mark(gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE, 167);
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    rig.mark(gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE, 168);
    rig.runs_after_all(order);

    // A share the kernel no longer tells is no reading, and none opens the machine.
    let (order, key) = rig.asked_not_sent("untold");
    fs::remove_file(kernel.root.join("pressure/cpu")).expect("the CPU's share");
    rig.barred(order, key, &gpu_words::PRESSURE_UNKNOWN, live);
    rig.home.close();
}
