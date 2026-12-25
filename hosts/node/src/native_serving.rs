//! What the serving host lets a native builder's turn do. One process serves the vault and another keeps the
//! clock: they share no memory, so nothing said at the door, and nothing kept in the clock's own process, makes an
//! effect native. This side reads that where both can see it and a caller can write neither: the job bound and armed
//! for this machine's local scope ([`crate::native_job`]), the standing `resumed` notes of both control places in the
//! vault, and the intent the Gate kept for the effect. An effect of the bound builder leaves only while that win
//! stands, is asked again before its first byte and while it waits, and stops with it.
//!
//! The Gate keeps no output of an off-the-record model ask. Its hand-over is here too: the output of an ask whose
//! request left through this host's own port, to the call that asked it, the same output and the same receipt at every
//! look, until that call says that it holds them. A made answer is let go at its taker's word and never because it was
//! sent, for a reply can be lost on its way. With no word it stays in this host's memory until the bound takes it.

use crate::native_job::{self, BoundJob};
use crate::outside::local_scope::{self, LocalScope};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::effect::rows::read_intent;
use core_gate::effect::{IntentKey, LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::meter::Quote;
use core_gate::types::{CallId, ReadState, Receipt};
use core_pack_api::leave::WindowCodec;
use core_pack_api::outside::{duplex, named};
use core_pack_api::rows::store::{RowIndex, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, LookUpVerdict,
    MadeOn, Pin, TestRun,
};
use core_rows::document::DocumentId;
use core_rows::layout::DocumentCut;
use core_rows::scope::{Moment, Place};
use pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use zeroize::Zeroizing;

/// How long an armed win stands after the clock last renewed it: a clock that died stops its builder's effects.
pub const WIN_LEASE: Duration = Duration::from_secs(5);

/// The most asks kept here: those in flight, and those whose answer waits for its taker's word.
const MOST_ASKS: usize = 64;

/// Why an effect of a native builder does not leave.
pub const WIN_DOES_NOT_STAND: &str = "the native builder's win does not stand";

/// Why an effect of a native lead's turn does not leave.
pub const LEADS_WIN_DOES_NOT_STAND: &str = "the native lead's win does not stand";

/// What the home side of a program asks of a limit for one model send of a native builder: the Gate judges it.
pub type QuoteFn = fn(&ReadState, CallId, Id, Place, &[u8]) -> Result<Quote, Refusal>;
static QUOTE: OnceLock<QuoteFn> = OnceLock::new();

/// This program's serving host admits a native builder's effects, each model send at what `quote` asks for it.
pub fn install(quote: QuoteFn) {
    QUOTE.set(quote).expect("one quote per host");
}

/// What an act of a native builder's program does next: from what the builder's harness laid down for that program, and
/// what the act asks. `None`: one of the two does not read.
pub type ActsFn = fn(&[u8], &[u8]) -> Option<Vec<u8>>;
static ACTS: OnceLock<ActsFn> = OnceLock::new();

/// This program's serving host serves the acts of a native builder's program by `acts`, on each of its openings.
pub fn install_acts(acts: ActsFn) {
    ACTS.get_or_init(|| acts);
}

/// The quote this program installed; none: it runs no native builder.
pub(crate) fn installed() -> Option<QuoteFn> {
    QUOTE.get().copied()
}

/// The vault as a port was last shown it.
struct Seen {
    snapshot: core_store::Snapshot,
    seq: u64,
    /// The standing `resumed` note of each place with a wake control.
    resumed: BTreeMap<Place, Id>,
    at: Moment,
    when: Instant,
}

impl Seen {
    /// When `at` comes, on this process's own clock; `None`: it is past.
    fn instant_of(&self, at: Moment) -> Option<Instant> {
        let left = Duration::from_millis(at.0.checked_sub(self.at.0)?);
        Instant::now().checked_add(left.checked_sub(self.when.elapsed())?)
    }
}

/// The host's side of those acts (the port `program.builder` of the pack `program`): it answers while the builder's win
/// stands and its harness laid something down for the program that runs, and it changes nothing.
pub(crate) struct Acts(pub(crate) Arc<NativeServing>);

impl OutsidePort for Acts {
    fn send(&self, _: Id, request: &[u8]) -> SendOutcome {
        match self.next(request) {
            Some(body) => SendOutcome::Sent {
                answer: FarAnswer {
                    status: 200,
                    headers: vec![],
                    body,
                }
                .encode(),
            },
            None => SendOutcome::Failed {
                why: "no program of this builder's own turn is served here now".into(),
            },
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

impl Acts {
    fn next(&self, request: &[u8]) -> Option<Vec<u8>> {
        let asked = WireRequest::read(request)?.payload;
        // It says first who asks: the act's proved actor, as the pack wrote it.
        let (builder, _) = postcard::take_from_bytes::<Id>(&asked).ok()?;
        matches!(self.0.admission(builder), Admission::Native(_)).then_some(())?;
        let laid = native_job::laid_acts(&self.0.scope.state, builder)?;
        ACTS.get()?(&laid, &asked)
    }
}

/// One model ask of a native builder whose request left through this host's port.
struct Ask {
    fill: CallId,
    output: Option<Zeroizing<Vec<u8>>>,
    made: Option<Receipt>,
    /// A look was handed both, and its taker has not said yet that it holds them.
    handed: bool,
}

/// Whether an effect may leave, and how it is stopped.
pub(crate) enum Admission {
    /// Not a native builder's effect: it leaves as every other does.
    Ordinary,
    /// A native builder's effect that may not leave now.
    Refused(&'static str),
    /// It may leave, and must stop when this answers `None`, or at the instant it gives.
    Native(Arc<dyn Fn() -> Option<Instant> + Send + Sync>),
}

/// The native side of one serving host. Made by the program that opens it with a local scope, never at the door.
pub struct NativeServing {
    scope: LocalScope,
    quote: QuoteFn,
    seen: Mutex<Option<Seen>>,
    asks: Mutex<BTreeMap<Id, Ask>>,
}

impl std::fmt::Debug for NativeServing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeServing")
            .field("place", &self.scope.place)
            .finish_non_exhaustive()
    }
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl NativeServing {
    pub fn new(scope: LocalScope, quote: QuoteFn) -> Arc<Self> {
        Arc::new(Self {
            scope,
            quote,
            seen: Mutex::new(None),
            asks: Mutex::default(),
        })
    }

    /// The vault as the Gate shows it to a port, before each send and at each tick.
    pub(crate) fn observe(&self, read: &ReadState) {
        let seq = read.snapshot.seq();
        let mut seen = held(&self.seen);
        if let Some(seen) = seen.as_mut().filter(|seen| seen.seq == seq) {
            (seen.at, seen.when) = (read.times.authority, Instant::now());
            return;
        }
        let resumed = local_scope::resumed_notes(read);
        *seen = Some(Seen {
            snapshot: read.snapshot.clone(),
            seq,
            resumed,
            at: read.times.authority,
            when: Instant::now(),
        });
    }

    /// The jobs bound for `builder` whose deadline has not passed: while there is one, the builder's effects are a
    /// native turn's. `None`: what is bound on this machine cannot be read.
    fn bound_for(&self, builder: Id) -> Option<Vec<BoundJob>> {
        let jobs = native_job::jobs_of_builder(&self.scope.state, builder).ok()?;
        let now = self.now();
        Some(jobs.into_iter().filter(|job| now < job.deadline).collect())
    }

    /// The vault's time as this host last saw it, and what passed since.
    fn now(&self) -> Moment {
        held(&self.seen).as_ref().map_or(Moment(0), |seen| {
            Moment(
                seen.at
                    .0
                    .saturating_add(seen.when.elapsed().as_millis() as u64),
            )
        })
    }

    /// The deadline of `job` while its win stands, as this host last saw both stops; `None`: it does not stand. The
    /// win, and when its clock last renewed it, are read from the disk each time, so a disarm is seen at the next look.
    fn until(&self, builder: Id, job: Id) -> Option<Instant> {
        let renewed = native_job::renewed_at(&self.scope.state, job)?;
        (SystemTime::now()
            .duration_since(renewed)
            .unwrap_or_default()
            < WIN_LEASE)
            .then_some(())?;
        let job = self
            .bound_for(builder)?
            .into_iter()
            .find(|bound| bound.key == job)?;
        let seen = held(&self.seen);
        let seen = seen.as_ref()?;
        native_job::win_stands_now(&job, &seen.resumed).then_some(())?;
        seen.instant_of(job.deadline)
    }

    /// The same of the win `win` of a lead's own turn.
    fn lead_until(&self, lead: Id, win: Id) -> Option<Instant> {
        let (kept, renewed) = native_job::lead_win(&self.scope.state, lead).ok()??;
        let since = SystemTime::now().duration_since(renewed);
        let seen = held(&self.seen);
        let seen = seen.as_ref()?;
        (kept.active
            && kept.win_id == win
            && since.unwrap_or_default() < WIN_LEASE
            && seen.resumed.get(&kept.place) == Some(&kept.resumed))
        .then_some(())?;
        seen.instant_of(kept.until)
    }

    fn admission(self: &Arc<Self>, builder: Id) -> Admission {
        let Some(jobs) = self.bound_for(builder) else {
            return Admission::Refused("what is bound on this machine cannot be read");
        };
        if jobs.is_empty() {
            return self.lead_admission(builder);
        }
        let Some(job) = jobs
            .iter()
            .find(|job| self.until(builder, job.key).is_some())
            .map(|job| job.key)
        else {
            return Admission::Refused(WIN_DOES_NOT_STAND);
        };
        let serving = self.clone();
        Admission::Native(Arc::new(move || serving.until(builder, job)))
    }

    /// The same of a person no job is bound for: from the win of a turn of their own as a lead until that turn's time is
    /// over, what they send is that turn's.
    fn lead_admission(self: &Arc<Self>, lead: Id) -> Admission {
        let win = match native_job::lead_win(&self.scope.state, lead) {
            Ok(Some((win, _))) if self.now() < win.until => win.win_id,
            Ok(_) => return Admission::Ordinary,
            Err(_) => return Admission::Refused("what is armed on this machine cannot be read"),
        };
        if self.lead_until(lead, win).is_none() {
            return Admission::Refused(LEADS_WIN_DOES_NOT_STAND);
        }
        let serving = self.clone();
        Admission::Native(Arc::new(move || serving.lead_until(lead, win)))
    }

    /// Whether the run `actor` (the act's proved actor, as hex) asked may start now.
    pub(crate) fn admit_run(self: &Arc<Self>, actor: &str) -> Admission {
        let person = core_base::hex::decode_vec(actor).and_then(|bytes| Id::from_stored(&bytes));
        person.map_or(Admission::Ordinary, |person| self.admission(person))
    }

    /// Whether the named send under `sent_under` may start now, read from the intent the Gate kept for it. A send
    /// that may is the one the ask outside it waits for.
    pub(crate) fn admit_send(self: &Arc<Self>, sent_under: Id) -> Admission {
        let fill = CallId(sent_under);
        let kept = held(&self.seen).as_ref().and_then(|seen| {
            read_intent(
                &seen.snapshot,
                &IntentKey {
                    call: fill,
                    number: 0,
                },
            )
            .ok()
            .flatten()
        });
        let Some(kept) = kept else {
            return Admission::Refused("the send has no kept intent");
        };
        let Some(person) = kept.for_whom.person_id() else {
            return Admission::Ordinary;
        };
        let admission = self.admission(person);
        if let (Admission::Native(_), Some(outer)) = (&admission, kept.outer) {
            self.keep_ask(outer, fill);
        }
        admission
    }

    /// Keeps the ask `call`, which waits for the send `fill`. Where the bound is reached, an answer that was handed
    /// over goes before any that was not: a taker's word that was lost pushes out no ask in flight.
    fn keep_ask(&self, call: CallId, fill: CallId) {
        let mut asks = held(&self.asks);
        while asks.len() >= MOST_ASKS {
            let handed = asks.iter().find(|(_, ask)| ask.handed);
            let goes = handed.or(asks.first_key_value()).map(|(id, _)| *id);
            if let Some(goes) = goes {
                asks.remove(&goes);
            }
        }
        asks.insert(
            call.0,
            Ask {
                fill,
                output: None,
                made: None,
                handed: false,
            },
        );
    }

    /// What the home side asks of a limit for the native builder's send; nobody else's send has a quote here.
    pub(crate) fn quote(
        self: &Arc<Self>,
        read: &ReadState,
        call: CallId,
        person: Id,
        place: Place,
        request: &[u8],
    ) -> Result<Quote, Refusal> {
        self.observe(read);
        match self.admission(person) {
            Admission::Native(_) => (self.quote)(read, call, person, place, request),
            Admission::Refused(why) => Err(Refusal::new(core_gate::words::NOT_AVAILABLE_HERE, why)),
            Admission::Ordinary => Err(Refusal::new(
                core_gate::words::NOT_AVAILABLE_HERE,
                "this port provides no metering quote",
            )),
        }
    }

    /// The output of an ask that ended, kept for the call that asked it when its request left through this host's port.
    fn keep_output(&self, act: Id, output: &[u8]) {
        if let Some(ask) = held(&self.asks).get_mut(&act) {
            ask.output = Some(Zeroizing::new(output.to_vec()));
        }
    }

    /// The receipts of the acts a tick ended: the asks' own are kept beside their output.
    pub(crate) fn keep_receipts(&self, receipts: &[Receipt]) {
        let mut asks = held(&self.asks);
        for receipt in receipts {
            if let Some(ask) = asks.get_mut(&receipt.call.0) {
                ask.made = Some(receipt.clone());
            }
        }
    }

    /// What this host knows of the ask `call` beside the Gate's answer to its caller: the send it waits for, and,
    /// once it ended, the tick's receipt with the output. Handing them over removes nothing: the reply may be lost.
    pub(crate) fn told(&self, call: CallId, ended: bool) -> Value {
        let mut asks = held(&self.asks);
        let Some(ask) = asks.get_mut(&call.0) else {
            return Value::Null;
        };
        let fill = json!(ask.fill);
        let (true, Some(output), Some(made)) = (ended, &ask.output, &ask.made) else {
            return json!({"fill": fill});
        };
        let told = json!({
            "fill": fill,
            "made": made,
            "output_raw": core_base::hex::encode(output),
        });
        ask.handed = true;
        told
    }

    /// The word of the caller of the ask `call` that it holds the answer it was handed: the answer is let go, its
    /// output wiped. One that was never handed over stays.
    pub(crate) fn let_go(&self, call: CallId) {
        let mut asks = held(&self.asks);
        if asks.get(&call.0).is_some_and(|ask| ask.handed) {
            asks.remove(&call.0);
        }
    }
}

/// The routing pack's own body, its answers to off-the-record asks kept for the calls that asked them.
pub struct Tap {
    pub body: Arc<dyn CompiledBody + Send + Sync>,
    pub serving: Arc<NativeServing>,
}

impl CompiledBody for Tap {
    fn pin(&self) -> Pin {
        self.body.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let answer = self.body.call(name, cx, view, input, core)?;
        if *name == ATTEMPT_FREE_UNKEPT && !answer.output.is_empty() {
            self.serving.keep_output(cx.act, &answer.output);
        }
        Ok(answer)
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        self.body.select_power(name, cx, view, input, pick)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.hook(hook, cx, view, point)
    }

    fn budget_progress(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.budget_progress(hook, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.body.test_run()
    }

    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        self.body.read_look_up(operation, answer)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.body.reads_input(verb, input)
    }

    fn named_reader(&self, frame: &named::Frame) -> Option<Box<dyn named::Reader>> {
        self.body.named_reader(frame)
    }

    fn session_step(&self, input: duplex::StepInput<'_>) -> Result<duplex::StepOutput, Refusal> {
        self.body.session_step(input)
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        self.body.shipped_files()
    }

    fn settles_update(&self, line: DocumentId, at: &DocumentCut) -> Option<(Name, Vec<u8>)> {
        self.body.settles_update(line, at)
    }

    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        self.body.made_on(verb, args)
    }

    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        self.body.words_of(view, kept)
    }

    fn window_codec(&self) -> Option<&dyn WindowCodec> {
        self.body.window_codec()
    }

    fn row_indexes(&self) -> Vec<RowIndex> {
        self.body.row_indexes()
    }
}

/// The Gate's id of a native builder's model ask, from its name: the six parts [`CallId::of`] is made of, as
/// `native.attempt:<session>:<turn>:<ordinal>:<operation>:<digest>`. `None`: the name is an ordinary call's.
pub(crate) fn id_of_ask(name: &str) -> Option<CallId> {
    let id = |hex: &str| {
        core_base::hex::decode_vec(hex)
            .and_then(|bytes| Id::from_stored(&bytes))
            .filter(|id| id.to_hex() == hex)
    };
    let parts: Vec<&str> = name.split(':').collect();
    let ["native.attempt", session, turn, ordinal, operation, digest] = parts[..] else {
        return None;
    };
    let number: u32 = ordinal.parse().ok()?;
    if number.to_string() != ordinal || operation.is_empty() {
        return None;
    }
    Some(CallId::of(&[
        b"native.attempt",
        &id(session)?.to_stored(),
        &id(turn)?.to_stored(),
        &number.to_le_bytes(),
        operation.as_bytes(),
        &id(digest)?.to_stored(),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use proptest::prelude::*;

    /// The entries of a body have defaults: one the tap does not pass on is lost and no build says so.
    #[test]
    fn the_tap_passes_on_every_entry_of_a_body() {
        let entries = |source: &str, head: &str| -> Vec<String> {
            let (_, block) = source.split_once(head).expect("the block begins");
            let (block, _) = block.split_once("\n}\n").expect("the block ends");
            let mut names: Vec<String> = block
                .lines()
                .filter_map(|line| line.strip_prefix("    fn ")?.split_once('('))
                .map(|(name, _)| name.to_owned())
                .collect();
            names.sort();
            names
        };
        let body = include_str!("../../../core/core-pack-api/src/body.rs");
        let body = entries(body, "\npub trait CompiledBody {\n");
        let tap = entries(
            include_str!("native_serving.rs"),
            "\nimpl CompiledBody for Tap {\n",
        );
        assert!(body.contains(&"call".to_owned()), "{body:?}");
        assert_eq!(tap, body);
    }

    proptest! {
        /// A name in the ask's form is the id of its six parts and of no other name; every other name stays an
        /// ordinary call's.
        #[test]
        fn an_asks_name_is_the_id_of_its_six_parts(
            seeds in any::<[[u8; 4]; 3]>(),
            ordinal in any::<u32>(),
            operation in "[a-z.]{1,12}",
        ) {
            let [session, turn, digest] =
                seeds.map(|seed| Id::of(Purpose::new("test.native.ask"), &[&seed]));
            let named = |ordinal: &str| {
                let (session, turn) = (session.to_hex(), turn.to_hex());
                format!("native.attempt:{session}:{turn}:{ordinal}:{operation}:{}", digest.to_hex())
            };
            let name = named(&ordinal.to_string());
            let parts = CallId::of(&[
                b"native.attempt",
                &session.to_stored(),
                &turn.to_stored(),
                &ordinal.to_le_bytes(),
                operation.as_bytes(),
                &digest.to_stored(),
            ]);
            prop_assert_eq!(id_of_ask(&name), Some(parts));
            prop_assert_ne!(parts, CallId::of(&[name.as_bytes()]));
            prop_assert_eq!(id_of_ask(&name[1..]), None);
            prop_assert_eq!(id_of_ask(&format!("{name}:more")), None);
            prop_assert_eq!(id_of_ask(&named(&format!("0{ordinal}"))), None);
        }
    }

    /// A bound that is full lets an answer that was handed over go before any that was not, whatever their ids: an ask
    /// in flight, and an answer that is made and waits for its first look, stay.
    #[test]
    fn a_full_bound_lets_a_handed_answer_go_before_an_ask_in_flight() {
        let id = |label: &str| Id::of(Purpose::new("test.native.bound"), &[label.as_bytes()]);
        let nowhere = std::path::PathBuf::new;
        let scope = LocalScope {
            machine: id("machine"),
            place: Place::whole_world(id("world")),
            room: id("room"),
            lead: id("lead"),
            mirror: nowhere(),
            state: nowhere(),
            scratch: nowhere(),
            account: "worker".into(),
            line: id("line"),
            unit: Name::new("second"),
        };
        let person = json!({"kind": "Person", "id": id("builder")});
        let receipt = |ask: CallId| -> Receipt {
            let made = json!({
                "id": ask, "call": ask, "verb": ATTEMPT_FREE_UNKEPT, "actor": person,
                "for_whom": person, "place": scope.place, "at": 1, "machine": scope.machine,
                "under": [], "end": "Applied", "word": null, "changed": [], "acts": [], "outer": null,
            });
            serde_json::from_value(made).expect("a receipt")
        };
        let serving = NativeServing::new(scope.clone(), |_, _, _, _, _| unreachable!());
        let mut asks: Vec<CallId> = (0..MOST_ASKS)
            .map(|n| CallId(id(&format!("ask {n}"))))
            .collect();
        asks.sort();
        for ask in &asks {
            serving.keep_ask(*ask, *ask);
        }
        // The answers of the first and of the last are made, and a look is handed the last one's alone.
        let handed = asks[MOST_ASKS - 1];
        for ask in [asks[0], handed] {
            serving.keep_output(ask.0, b"an answer");
            serving.keep_receipts(&[receipt(ask)]);
        }
        let told = serving.told(handed, true);
        assert_eq!(told["output_raw"], core_base::hex::encode(b"an answer"));

        let one_more = CallId(id("one ask more"));
        serving.keep_ask(one_more, one_more);
        asks.push(one_more);
        let gone = |ask: &&CallId| serving.told(**ask, false).is_null();
        assert_eq!(asks.iter().filter(gone).collect::<Vec<_>>(), [&handed]);
    }

    /// A lead's sends are a native turn's from its win until that turn's time is over, and leave in between only while the
    /// win is active, its clock renews it, and the place's wakes go on by the very word it was won under.
    #[test]
    fn a_leads_sends_leave_only_while_its_win_stands() {
        use crate::native_job::{LeadWin, arm_lead, disarm_lead};
        use std::os::unix::fs::PermissionsExt;
        let id = |label: &str| Id::of(Purpose::new("test.native.lead"), &[label.as_bytes()]);
        let folder = tempfile::tempdir().unwrap();
        let [mirror, state, scratch] = ["mirror", "state", "scratch"].map(|name| {
            let at = folder.path().join(name);
            std::fs::create_dir(&at).unwrap();
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o700)).unwrap();
            at
        });
        let scope = LocalScope {
            machine: id("machine"),
            place: Place::whole_world(id("world")),
            room: id("room"),
            lead: id("lead"),
            mirror,
            state,
            scratch,
            account: "worker".into(),
            line: id("line"),
            unit: Name::new("second"),
        };
        let serving = NativeServing::new(scope.clone(), |_, _, _, _, _| unreachable!());
        let (store, _write) = core_store::Store::open_in_memory();
        let shown = |at: u64, word: Option<&str>| {
            *held(&serving.seen) = Some(Seen {
                snapshot: store.snapshot(),
                seq: 0,
                resumed: word
                    .map(|word| (scope.place, id(word)))
                    .into_iter()
                    .collect(),
                at: Moment(at),
                when: Instant::now(),
            });
        };
        let says = || match serving.admission(scope.lead) {
            Admission::Ordinary => "ordinary",
            Admission::Refused(why) => why,
            Admission::Native(until) if until().is_some() => "native",
            Admission::Native(_) => "over",
        };
        shown(1_000, Some("resumed"));
        assert_eq!(says(), "ordinary");

        let win = LeadWin {
            win_id: id("win"),
            lead: scope.lead,
            place: scope.place,
            resumed: id("resumed"),
            until: Moment(600_000),
            active: true,
        };
        arm_lead(&scope, &win).unwrap();
        assert_eq!(says(), "native");
        for word in [None, Some("resumed again")] {
            shown(1_000, word);
            assert_eq!(says(), LEADS_WIN_DOES_NOT_STAND, "{word:?}");
        }
        shown(1_000, Some("resumed"));
        let file = scope.state.join("native_leads").join(scope.lead.to_hex());
        let kept = std::fs::File::options().write(true).open(&file).unwrap();
        kept.set_modified(SystemTime::now() - WIN_LEASE).unwrap();
        assert_eq!(says(), LEADS_WIN_DOES_NOT_STAND, "its clock died");
        arm_lead(&scope, &win).unwrap();
        assert_eq!(says(), "native");

        disarm_lead(&scope, scope.lead).unwrap();
        assert_eq!(says(), LEADS_WIN_DOES_NOT_STAND);
        shown(600_000, Some("resumed"));
        assert_eq!(says(), "ordinary", "the turn's time is over");
        std::fs::write(&file, "torn").unwrap();
        assert_eq!(says(), "what is armed on this machine cannot be read");
    }
}
