//! A resident's own timers in a real vault, by the test's own clock: `dispatch` beside `timers`, a project the resident
//! works at, and no model. A wake is read where `dispatch` keeps it.

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_dispatch::Cause;
use pack_agent_dispatch::kinds::CURSOR;
use pack_timers::forms::{ArmArgs, ChangeArgs, State, TimerList, TimerRef, TimerSeen, TimerSet};
use pack_timers::{PACK, body, declaration, keys, verbs, words};
use proofs_host::{Build, LetIn, SettingPlace, Vault, log_place, refused};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// The wakes among the rows of `dispatch.cursor`, as that pack writes them.
#[derive(Debug, Serialize, Deserialize)]
enum CursorRow {
    Wake(Wake),
}

#[derive(Debug, Serialize, Deserialize)]
struct Wake {
    wake: Id,
    agent: Id,
    cause: Cause,
    line: Option<RowKey>,
    class: Option<u8>,
    job: Option<u8>,
    from: Option<RowKey>,
    woken_by: Id,
    woken_at: Moment,
    place: Place,
}

struct Home {
    vault: Vault,
    /// The project the resident works at.
    desk: Place,
    resident: LetIn,
}

/// Close and reopen the vault to read every wake, earliest first.
fn wakes_in(vault: &mut Vault) -> Vec<Wake> {
    let rows = vault.rows_and_reopen().into_iter();
    let mut wakes: Vec<Wake> = rows
        .filter(|(key, _)| key.table == CURSOR && key.key.ends_with(b"/wake"))
        .map(|(_, row)| row.read_in_form::<CursorRow>())
        .map(|read| read.expect("a wake reads as its form"))
        .map(|CursorRow::Wake(wake)| wake)
        .collect();
    wakes.sort_by_key(|wake| wake.woken_at);
    wakes
}

impl Home {
    fn new() -> Home {
        let build = Build::default()
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(declaration(), body());
        let mut vault = Vault::open(build);
        vault.install(&pack_agent_dispatch::declaration());
        vault.install(&declaration());
        let desk = vault.start_project("desk", log_place().world);
        let resident = vault.let_in_agent("resident", Some(desk));
        vault.name_agent(resident.person);
        Home {
            vault,
            desk,
            resident,
        }
    }

    /// A call of the resident's at its desk, done.
    fn call<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        let resident = Some(self.resident.key);
        self.vault.done_by(resident, verb, args, self.desk)
    }

    fn arm(&mut self, words: &str, when: Trigger) -> TimerSet {
        self.call(verbs::ARM, &arm_args(words, when))
    }

    fn turn(&mut self, verb: Name, timer: Id) -> TimerSet {
        self.call(verb, &TimerRef { timer })
    }

    fn read(&mut self, timer: Id) -> TimerSeen {
        self.call(verbs::READ, &TimerRef { timer })
    }

    /// The word the resident's call at its desk is refused with.
    fn refused<T: Serialize>(&mut self, verb: Name, args: &T) -> Name {
        let answer = self
            .vault
            .call_as(&self.resident.key, verb, args, self.desk);
        refused(answer).word
    }

    /// When each wake's occurrence was due: the end of the key of the row it names as its cause.
    fn rung(&mut self) -> Vec<Moment> {
        let due = |wake: &Wake| {
            let due = wake.cause.row.key.last_chunk().expect("a moment");
            Moment(u64::from_be_bytes(*due))
        };
        wakes_in(&mut self.vault).iter().map(due).collect()
    }
}

fn arm_args(words: &str, when: Trigger) -> ArmArgs {
    let words = words.to_string();
    ArmArgs { words, when }
}

fn every(period_ms: u64, first: u64) -> Trigger {
    let first = Some(Moment(first));
    Trigger::Every { period_ms, first }
}

#[test]
fn a_timer_once_at_a_moment_wakes_its_armer_once_with_its_words() {
    let mut home = Home::new();
    let at = Moment(home.vault.now() + HOUR);
    let armed = home.arm("water the lemon tree", Trigger::At(at));
    assert_eq!(armed.next_due, Some(at));

    home.vault.tick_after(HOUR / 2);
    assert!(home.vault.open_asks().is_empty() && wakes_in(&mut home.vault).is_empty());

    // Due. The wake is a plain nested call under the pack's own Grant from inside its firing job:
    // in a vault as made it wakes the armer at once and opens no ask.
    home.vault.tick_after(HOUR / 2);
    assert!(home.vault.open_asks().is_empty());

    let wakes = wakes_in(&mut home.vault);
    let [wake] = wakes.as_slice() else {
        panic!("one wake: {wakes:?}")
    };
    assert_eq!(wake.agent, home.resident.person.0);
    assert_eq!(wake.woken_by, pack_holder(&PACK).id);
    // It names the timer, by its own row, and the timer has the words.
    assert_eq!(wake.from, Some(RowKey::by_id(TABLE_ENTITY, armed.timer)));
    let timer = home.read(armed.timer);
    assert_eq!(timer.words, "water the lemon tree");
    assert_eq!(timer.next_due, None);
    let last = timer.last.expect("it has fired");
    assert_eq!((last.due, last.woken), (at, true));

    home.vault.tick_after(DAY);
    home.vault.ticks(4);
    assert_eq!(wakes_in(&mut home.vault).len(), 1);
}

#[test]
fn a_timer_every_period_across_a_stop_and_start_fires_by_the_late_rule_never_twice() {
    let mut home = Home::new();
    let ask_row = home.vault.always_ask_for_effect_of(
        pack_agent_dispatch::effects::RUN_ROWS,
        pack_holder(&PACK).id,
    );
    let first = home.vault.now() + HOUR;
    let due = |n| Moment(first + n * HOUR);
    let timer = home.arm("look at the queue", every(HOUR, first)).timer;

    // Under an Owner's row that holds the wake, his no is for one occurrence, and the timer goes on.
    home.vault.tick_after(HOUR);
    home.vault.refuse_the_one_open_ask();
    home.vault.ticks(8);
    let after_the_no = home.read(timer);
    let last = after_the_no.last.expect("it has fired");
    assert_eq!((last.due, last.woken), (due(0), false));
    assert_eq!(after_the_no.next_due, Some(due(1)));

    home.vault.take_back_mode_row(ask_row);
    home.vault.tick_after(HOUR);
    assert_eq!(home.rung(), [due(1)]);

    // Stopped over the next four of its times. Up again, it fires late, once for them all, and goes on at its own
    // times.
    home.vault.close();
    home.vault.machine.later(4 * HOUR + HOUR / 2);
    home.vault.reopen();
    home.vault.ticks(4);
    assert_eq!(home.rung(), [due(1), due(2)]);
    assert_eq!(home.read(timer).next_due, Some(due(6)));

    // Another stop and start fires nothing again.
    home.vault.ticks(4);
    assert_eq!(home.rung(), [due(1), due(2)]);
    home.vault.tick_after(HOUR);
    assert_eq!(home.rung(), [due(1), due(2), due(6)]);
}

#[test]
fn a_paused_timer_does_not_fire_and_a_disarmed_one_is_not_listed_as_due() {
    let mut home = Home::new();
    let ask_row = home.vault.always_ask_for_effect_of(
        pack_agent_dispatch::effects::RUN_ROWS,
        pack_holder(&PACK).id,
    );
    let at = Moment(home.vault.now() + HOUR);
    let once = home.arm("call the bank", Trigger::At(at)).timer;

    // Under an Owner's row that holds the wake, pausing while it waits makes his yes wake nobody.
    home.vault.tick_after(HOUR);
    home.turn(verbs::PAUSE, once);
    home.vault.confirm_the_one_open_ask();

    home.vault.take_back_mode_row(ask_row);
    let hourly = every(HOUR, home.vault.now() + HOUR);
    let hourly = home.arm("stretch", hourly).timer;
    home.turn(verbs::DISARM, hourly);
    home.vault.tick_after(DAY);
    assert!(wakes_in(&mut home.vault).is_empty());
    let list: TimerList = home.call(verbs::LIST, &());
    let listed = list.timers.iter().map(|t| (t.timer, t.state, t.next_due));
    assert_eq!(listed.collect::<Vec<_>>(), [(once, State::Paused, None)]);

    // Only its armer turns it.
    let other = home.vault.let_in("other", Some(home.desk)).key;
    let resume = TimerRef { timer: once };
    let answer = home
        .vault
        .call_as(&other, verbs::RESUME, &resume, home.desk);
    assert_eq!(refused(answer).word, words::NOT_YOURS);

    // Set going again, it is due at once for the moment it missed, and rings once.
    let resumed = home.turn(verbs::RESUME, once);
    home.vault.tick_after(DAY);
    assert_eq!(home.rung(), [resumed.next_due.expect("it is due")]);
}

#[test]
fn one_read_lists_every_timer_of_a_place_with_next_due_and_last_firing() {
    let mut home = Home::new();
    home.vault.never_ask_for_reversible_work();
    let shed = home.vault.start_project("shed", log_place().world);
    let owner = home.vault.owner_person().0;
    let resident = home.resident.person.0;
    let start = home.vault.now();

    let once = home.arm("take out the bins", Trigger::At(Moment(start + HOUR)));
    let queue = home.arm("look at the queue", every(HOUR, start + HOUR));
    // 09:30 in Kolkata is 04:00 UTC, and the test's clock starts at 1970-01-01T00:00 UTC.
    let morning = Trigger::Civil {
        hour: 9,
        minute: 30,
        zone: "Asia/Kolkata".to_string(),
        days: Vec::new(),
    };
    let blinds = arm_args("open the blinds", morning);
    let blinds: TimerSet = home.vault.owner(verbs::ARM, &blinds, home.desk);
    let roof = arm_args("look at the roof", every(DAY, start + DAY));
    let roof: TimerSet = home.vault.owner(verbs::ARM, &roof, shed);
    home.vault.tick_after(HOUR);
    let change = ChangeArgs {
        timer: queue.timer,
        words: Some("look at the long queue".to_string()),
        when: Some(every(HOUR, start + 3 * HOUR)),
    };
    let _: TimerSet = home.call(verbs::CHANGE, &change);

    let line = |t: &TimerSeen| {
        let last = t.last.map(|last| (last.due.0, last.woken));
        let next = t.next_due.map(|next| next.0);
        (t.timer, t.armer, t.words.clone(), next, last)
    };
    let rang = Some((start + HOUR, true));
    let desk = [
        (
            queue.timer,
            resident,
            "look at the long queue".to_string(),
            Some(start + 3 * HOUR),
            rang,
        ),
        (
            blinds.timer,
            owner,
            "open the blinds".to_string(),
            Some(4 * HOUR),
            None,
        ),
        (
            once.timer,
            resident,
            "take out the bins".to_string(),
            None,
            rang,
        ),
    ];
    let list: TimerList = home.call(verbs::LIST, &());
    assert_eq!(list.timers.iter().map(line).collect::<Vec<_>>(), desk);

    // From a wider place the same read shows what stands inside it.
    let list: TimerList = home.vault.owner(verbs::LIST, &(), log_place());
    assert_eq!(list.timers.len(), 4);
    let at_the_shed = list.timers.iter().find(|t| t.place == shed);
    assert_eq!(at_the_shed.map(|t| t.timer), Some(roof.timer));
}

#[test]
fn no_bound_on_count_or_period_by_default_and_a_place_setting_may_set_one() {
    let mut home = Home::new();
    let tomorrow = home.vault.now() + DAY;
    let often = arm_args("count", every(1, tomorrow));
    let armed: Vec<TimerSet> = (0..40).map(|_| home.call(verbs::ARM, &often)).collect();

    let Axis::One(project) = home.desk.project else {
        panic!("the desk is a project")
    };
    for (key, value) in [(keys::COUNT_MAX, 40), (keys::PERIOD_MIN_MS, 3_600_000)] {
        let place = SettingPlace::Project(project);
        let value = Value::Int(value);
        let bound = SlotValue { key, place, value };
        let set = home.vault.owner_answer(SET, &bound, home.desk);
        home.vault.done_or_confirmed(set, &SET);
    }

    assert_eq!(home.refused(verbs::ARM, &often), words::PERIOD_TOO_SHORT);
    let oftener = ChangeArgs {
        timer: armed[0].timer,
        words: None,
        when: Some(every(HOUR - 1, tomorrow)),
    };
    assert_eq!(
        home.refused(verbs::CHANGE, &oftener),
        words::PERIOD_TOO_SHORT
    );
    let hourly = arm_args("count", every(HOUR, tomorrow));
    assert_eq!(home.refused(verbs::ARM, &hourly), words::TOO_MANY);
    // One disarmed makes room for one.
    home.turn(verbs::DISARM, armed[0].timer);
    let _: TimerSet = home.call(verbs::ARM, &hourly);
    assert_eq!(home.refused(verbs::ARM, &hourly), words::TOO_MANY);

    // The bounds are that place's own.
    let shed = home.vault.start_project("shed", log_place().world);
    let _: TimerSet = home.vault.owner(verbs::ARM, &often, shed);
}

// -----------------------------------------------------------------------------------------------
// Watches: a timer that runs its armer's skill or kept program as its armer, with nobody present.
// -----------------------------------------------------------------------------------------------

mod watch_support {
    use super::*;
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_gate::types::{CallId, CallReq};
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::decls::grant::{Holder, Reach, powers};
    use core_pack_api::decls::schedule::JobDecl;
    use core_pack_api::decls::schedule::When;
    use core_pack_api::rows::memory::Source;
    use core_pack_api::rows::scope::level;
    use core_pack_api::rows::store::{Batch, Draft, KindDecl, Shape, View};
    use core_pack_api::runner::{
        self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest, TrapText,
    };
    use core_pack_api::{
        ActContext, ActInput, Answer, ArmersProgramCall, ArmersProgramLanguage, BodyForm,
        CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint,
        InnerCall, Pin, Undo, VerbDecl, Version, Words,
    };
    use forms_dispatch::WakeArgs;
    use forms_skills::FilePart;
    use memo::{ListArgs, NoteSeen, PutArgs};
    use pack_code_mode::forms::GuestInput;
    use pack_skills::forms::{SaveArgs, Saved, VersionArgs};
    use pack_timers::forms::{ArmWatchArgs, WatchLanguage, WatchProgram};
    use proofs_host::KeyHandle;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// A tiny local stand-in pack named `memo` (so it never collides with real `pack-notes` powers
    /// asked by `pack-agent-dispatch`), providing `memo.note` records, `memo.note.put`, and
    /// `memo.note.list`.
    pub mod memo {
        use super::*;
        use core_pack_api::RolePreset;
        use core_pack_api::decls::grant::roles::{GUEST, MEMBER};
        use core_pack_api::rows::memory::{
            Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, RecordBody, TABLE_RECORD,
            WriteContext, Writer, WriterClass,
        };
        use core_pack_api::rows::scope::Window;
        use core_pack_api::rows::store::Indexed;

        pub const PACK: Name = Name::new("memo");
        pub const NOTE_KIND: Name = Name::new("memo.note");
        pub const PUT: Name = Name::new("memo.note.put");
        pub const LIST: Name = Name::new("memo.note.list");
        pub const EFFECT_NOTE_ROWS: Name = Name::new("memo.note_rows");

        const PUT_ARGS: Name = Name::new("memo.form.put_args");
        const PUT_OUTPUT: Name = Name::new("memo.form.put_output");
        const LIST_ARGS: Name = Name::new("memo.form.list_args");
        const NOTES: Name = Name::new("memo.form.notes");
        const INPUT_UNREADABLE: Name = Name::new("memo.input_unreadable");
        const NO_SUCH_ENTRY: Name = Name::new("memo.no_such_entry");

        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub struct PutArgs {
            pub text: String,
        }

        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub struct PutOutput {
            pub note: Id,
        }

        #[derive(Clone, Debug, Default, Serialize, Deserialize)]
        pub struct ListArgs {}

        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub struct NoteSeen {
            pub note: Id,
            pub text: String,
            pub written: Moment,
        }

        pub fn declaration() -> Declaration {
            let mut note = KindDecl::new(NOTE_KIND, TABLE_RECORD, Shape::Record);
            note.indexed = Indexed {
                words: true,
                vector: false,
                graph: false,
            };
            note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];

            let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
            d.body = BodyForm::Compiled;
            d.kinds = vec![note];
            d.effects = vec![EffectDecl {
                name: EFFECT_NOTE_ROWS,
                guarded: false,
            }];
            d.verbs = vec![
                VerbDecl::write(
                    PUT,
                    PUT_ARGS,
                    PUT_OUTPUT,
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[EFFECT_NOTE_ROWS],
                ),
                VerbDecl::read(LIST, LIST_ARGS, NOTES),
            ];
            d.words = Words {
                purposes: Vec::new(),
                receipt_words: Vec::new(),
                error_words: vec![INPUT_UNREADABLE, NO_SUCH_ENTRY],
                role_presets: vec![
                    RolePreset {
                        role: MEMBER,
                        powers: vec![PUT, LIST],
                    },
                    RolePreset {
                        role: GUEST,
                        powers: vec![LIST],
                    },
                ],
            };
            d
        }

        pub struct Body(Declaration);

        pub fn body() -> Body {
            Body(declaration())
        }

        impl CompiledBody for Body {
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
            ) -> Result<Answer, core_pack_api::base::register::Refusal> {
                let decl = self
                    .0
                    .verbs
                    .iter()
                    .find(|v| v.name == *name)
                    .ok_or_else(|| {
                        core_pack_api::base::register::Refusal::new(
                            NO_SUCH_ENTRY,
                            format!("memo has no verb {name}"),
                        )
                    })?;
                let frame = core_pack_api::read_input(decl, &cx.place, input)?;
                if *name == PUT {
                    let args: PutArgs = postcard::from_bytes(&frame.args).map_err(|_| {
                        core_pack_api::base::register::Refusal::new(
                            INPUT_UNREADABLE,
                            "bad memo.note.put args",
                        )
                    })?;
                    let new = NewRecord {
                        place: cx.place,
                        text: args.text,
                        fields: BTreeMap::new(),
                        source: Source::Generated,
                        level: level::PRIVATE,
                        written_from: Vec::new(),
                        origin: cx.act.to_stored().to_vec(),
                        occurred: None,
                    };
                    let write_cx = WriteContext {
                        writer: Writer {
                            id: cx.actor.id,
                            class: WriterClass::Agent,
                        },
                        at: cx.at,
                    };
                    let (id, batch) =
                        core.memory()
                            .put_record(view, &self.0.kinds[0], &write_cx, new)?;
                    return Ok(Answer {
                        output: postcard::to_allocvec(&PutOutput { note: id.0 })
                            .expect("put output"),
                        batch,
                        ..Answer::default()
                    });
                }
                if *name == LIST {
                    let _args: ListArgs = postcard::from_bytes(&frame.args).map_err(|_| {
                        core_pack_api::base::register::Refusal::new(
                            INPUT_UNREADABLE,
                            "bad memo.note.list args",
                        )
                    })?;
                    let filter = Filter {
                        kinds: vec![NOTE_KIND],
                        inside: Some(cx.place),
                        written: Window::ALWAYS,
                    };
                    let mut seen: Vec<NoteSeen> = core
                        .memory()
                        .read_rows(view, &TABLE_RECORD, &filter, 0)
                        .into_iter()
                        .filter_map(|s| {
                            let note = Id::from_stored(&s.key.key)?;
                            let body = s.row.read::<RecordBody>()?;
                            Some(NoteSeen {
                                note,
                                text: body.text,
                                written: s.row.stamp.when,
                            })
                        })
                        .collect();
                    seen.sort_by(|a, b| {
                        b.written.cmp(&a.written).then_with(|| a.note.cmp(&b.note))
                    });
                    return Ok(Answer {
                        output: postcard::to_allocvec(&seen).expect("notes output"),
                        ..Answer::default()
                    });
                }
                Err(core_pack_api::base::register::Refusal::new(
                    NO_SUCH_ENTRY,
                    format!("memo has no verb {name}"),
                ))
            }

            fn hook(
                &self,
                _hook: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _point: &HookPoint,
            ) -> Result<Vec<HookOutcome>, core_pack_api::base::register::Refusal> {
                Ok(Vec::new())
            }
        }
    }

    /// Stand-in in-program fence for watch scripts (comment directives that clear the Python screen):
    /// - `# count_then_wake <N>`: increments carried value and says "nothing" until reaching N, then "wake".
    /// - `# fail_pattern <csv of F|O>`: F traps with error, O answers "nothing" with value "ok-<run>".
    /// - `# list_notes_wake`: calls `memo.note.list`; wakes with note texts or traps on refusal.
    /// - `# list_notes_nothing`: calls `memo.note.list`; says "nothing" with note texts or traps on refusal.
    /// - `# call_and_record <verb>`: calls `<verb>` and records `"answered"` / `"refused:<word>"` / `"held"`, then says "nothing".
    /// - `# put_note <text>`: calls `memo.note.put` with `<text>`, returns "wake" if answered, traps if refused.
    #[derive(Default)]
    pub struct WatchFence {
        pub runs: AtomicUsize,
        pub seen_values: Arc<Mutex<Vec<Option<String>>>>,
        pub seen_at: Arc<Mutex<Vec<u64>>>,
        pub recorded_calls: Arc<Mutex<Vec<(Name, String)>>>,
    }

    struct WatchGuest {
        directive: String,
        prev_value: Option<String>,
        run_number: usize,
        pending_import: Option<(Name, String)>,
        trap: Option<String>,
        recorded_calls: Arc<Mutex<Vec<(Name, String)>>>,
    }

    impl InProgramFence for WatchFence {
        fn load(
            &self,
            code: &[u8],
            input: &[u8],
            _fuel: &mut u64,
        ) -> Result<Box<dyn InProgramGuest>, Name> {
            let run_number = self.runs.fetch_add(1, Ordering::SeqCst) + 1;
            let code = std::str::from_utf8(code).map_err(|_| Name::new("watch.not_utf8"))?;
            let guest_input: GuestInput =
                postcard::from_bytes(input).map_err(|_| Name::new("watch.bad_guest_input"))?;
            let json: serde_json::Value = serde_json::from_slice(&guest_input.input)
                .map_err(|_| Name::new("watch.bad_json_input"))?;
            let prev_value = json
                .get("value")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            self.seen_values
                .lock()
                .expect("seen_values lock")
                .push(prev_value.clone());
            if let Some(at) = json.get("at").and_then(serde_json::Value::as_u64) {
                self.seen_at.lock().expect("seen_at lock").push(at);
            }
            let directive = code
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(|l| l.strip_prefix("# ").unwrap_or(l).to_owned())
                .unwrap_or_default();
            Ok(Box::new(WatchGuest {
                directive,
                prev_value,
                run_number,
                pending_import: None,
                trap: None,
                recorded_calls: self.recorded_calls.clone(),
            }))
        }
    }

    impl InProgramGuest for WatchGuest {
        fn step(&mut self, answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
            if let Some((verb, mode)) = self.pending_import.take() {
                let answer = answer.expect("import answer");
                match mode.as_str() {
                    "list_wake" | "list_nothing" => match answer {
                        ImportAnswer::Answered { output } => {
                            let notes: Vec<NoteSeen> =
                                postcard::from_bytes(&output).unwrap_or_default();
                            let joined = notes
                                .into_iter()
                                .map(|n| n.text)
                                .collect::<Vec<_>>()
                                .join(",");
                            let body = if mode == "list_wake" {
                                serde_json::json!({
                                    "action": "wake",
                                    "words": format!("saw: {joined}"),
                                    "value": joined,
                                })
                            } else {
                                serde_json::json!({
                                    "action": "nothing",
                                    "value": format!("saw: {joined}"),
                                })
                            };
                            return GuestStep::Done {
                                output: serde_json::to_vec(&body).expect("json"),
                            };
                        }
                        ImportAnswer::Refused { word } => {
                            self.trap = Some(format!("{verb} refused: {word}"));
                            return GuestStep::Trapped { word };
                        }
                        ImportAnswer::DoneNotAtHand { word } => {
                            self.trap = Some(format!("{verb} not at hand: {word}"));
                            return GuestStep::Trapped { word };
                        }
                    },
                    "record" => {
                        let outcome = match answer {
                            ImportAnswer::Answered { .. } => "answered".to_owned(),
                            ImportAnswer::Refused { word } => format!("refused:{word}"),
                            ImportAnswer::DoneNotAtHand { word } => format!("not_at_hand:{word}"),
                        };
                        self.recorded_calls
                            .lock()
                            .expect("recorded_calls lock")
                            .push((verb, outcome.clone()));
                        let body = serde_json::json!({
                            "action": "nothing",
                            "value": outcome,
                        });
                        return GuestStep::Done {
                            output: serde_json::to_vec(&body).expect("json"),
                        };
                    }
                    "put_note" => match answer {
                        ImportAnswer::Answered { .. } => {
                            let body = serde_json::json!({
                                "action": "wake",
                                "words": "note written",
                                "value": "written",
                            });
                            return GuestStep::Done {
                                output: serde_json::to_vec(&body).expect("json"),
                            };
                        }
                        ImportAnswer::Refused { word } => {
                            self.trap = Some(format!("{verb} refused: {word}"));
                            return GuestStep::Trapped { word };
                        }
                        ImportAnswer::DoneNotAtHand { word } => {
                            // Held call escapes: codemode finishes EndedOnHeld with the ask open.
                            self.trap = Some(format!("{verb} held: {word}"));
                            return GuestStep::Trapped { word };
                        }
                    },
                    _ => unreachable!(),
                }
            }

            let mut parts = self.directive.splitn(2, ' ');
            let op = parts.next().unwrap_or("");
            let rest = parts.next().unwrap_or("").trim();
            match op {
                "count_then_wake" => {
                    let threshold: u32 = rest.parse().expect("threshold");
                    let next = self
                        .prev_value
                        .as_deref()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0)
                        + 1;
                    let body = if next < threshold {
                        serde_json::json!({
                            "action": "nothing",
                            "value": next.to_string(),
                        })
                    } else {
                        serde_json::json!({
                            "action": "wake",
                            "words": format!("reached {next}"),
                            "value": next.to_string(),
                        })
                    };
                    GuestStep::Done {
                        output: serde_json::to_vec(&body).expect("json"),
                    }
                }
                "fail_pattern" => {
                    let steps: Vec<&str> = rest.split(',').collect();
                    let kind = steps
                        .get(self.run_number.saturating_sub(1))
                        .copied()
                        .unwrap_or("O");
                    if kind == "F" {
                        self.trap = Some(format!("upstream error at try {}", self.run_number));
                        GuestStep::Trapped {
                            word: Name::new("watch.boom"),
                        }
                    } else {
                        let body = serde_json::json!({
                            "action": "nothing",
                            "value": format!("ok-{}", self.run_number),
                        });
                        GuestStep::Done {
                            output: serde_json::to_vec(&body).expect("json"),
                        }
                    }
                }
                "list_notes_wake" | "list_notes_nothing" => {
                    let verb = memo::LIST;
                    let mode = if op == "list_notes_wake" {
                        "list_wake"
                    } else {
                        "list_nothing"
                    };
                    self.pending_import = Some((verb.clone(), mode.to_owned()));
                    GuestStep::Import {
                        import: verb,
                        args: postcard::to_allocvec(&ListArgs::default()).expect("list args"),
                    }
                }
                "call_and_record" => {
                    let verb = Name::new(Box::leak(rest.to_owned().into_boxed_str()));
                    let args = if verb == memo::LIST {
                        postcard::to_allocvec(&ListArgs::default()).expect("list args")
                    } else if verb == Name::new("dispatch.wake") {
                        let wake = WakeArgs {
                            agent: Id::of(Purpose::new("watch.test"), &[b"agent"]),
                            cause: Cause {
                                kind: Name::new("timers.occurrence"),
                                row: RowKey::new(Name::new("timers.occurrence"), b"x".to_vec()),
                            },
                            line: None,
                            class: None,
                            job: None,
                            from: None,
                        };
                        postcard::to_allocvec(&wake).expect("wake args")
                    } else {
                        postcard::to_allocvec(&()).expect("unit")
                    };
                    self.pending_import = Some((verb.clone(), "record".to_owned()));
                    GuestStep::Import { import: verb, args }
                }
                "put_note" => {
                    let verb = memo::PUT;
                    self.pending_import = Some((verb.clone(), "put_note".to_owned()));
                    GuestStep::Import {
                        import: verb,
                        args: postcard::to_allocvec(&PutArgs {
                            text: rest.to_owned(),
                        })
                        .expect("put args"),
                    }
                }
                other => {
                    self.trap = Some(format!("unknown directive: {other}"));
                    GuestStep::Trapped {
                        word: Name::new("watch.bad_script"),
                    }
                }
            }
        }

        fn trap_text(&mut self) -> Option<TrapText> {
            self.trap.take().map(|s| TrapText::new(&s))
        }
    }

    pub struct WatchHome {
        pub vault: Vault,
        pub desk: Place,
        pub resident: LetIn,
        pub fence: Arc<WatchFence>,
    }

    impl WatchHome {
        /// Opens a vault with `dispatch`, `timers`, `codemode`, `skills`, and `memo` installed.
        /// When `resident_as_member` is false, the resident is admitted with no role so tests can
        /// grant and revoke exact powers without `MEMBER` defaults.
        pub fn with_extra(
            resident_as_member: bool,
            extra: impl FnOnce(Build) -> Build,
        ) -> WatchHome {
            let fence = Arc::new(WatchFence::default());
            let build = Build::default()
                .with_pack(
                    pack_agent_dispatch::declaration(),
                    pack_agent_dispatch::body(),
                )
                .with_pack(declaration(), body())
                .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
                .with_pack(pack_skills::declaration(), pack_skills::body())
                .with_pack(memo::declaration(), memo::body())
                .with_in_program_runner(runner::FENCE_IN_PROGRAM, fence.clone());
            let build = extra(build);
            let mut vault = Vault::open(build);
            vault.install(&pack_agent_dispatch::declaration());
            vault.install(&declaration());
            vault.install(&pack_code_mode::declaration());
            vault.install(&pack_skills::declaration());
            vault.install(&memo::declaration());
            let desk = vault.start_project("desk", log_place().world);
            let resident = vault.let_in_agent("resident", resident_as_member.then_some(desk));
            vault.name_agent(resident.person);
            if !resident_as_member {
                vault.give(
                    Holder::person(resident.person),
                    None,
                    &[
                        powers::READ,
                        powers::WORK,
                        verbs::ARM,
                        verbs::ARM_WATCH,
                        verbs::CHANGE,
                        verbs::PAUSE,
                        verbs::RESUME,
                        verbs::DISARM,
                        verbs::READ,
                        verbs::LIST,
                        pack_code_mode::verbs::EXECUTE,
                        pack_skills::verbs::SAVE,
                        pack_skills::verbs::GET,
                    ],
                    Reach::At(desk),
                );
            }
            WatchHome {
                vault,
                desk,
                resident,
                fence,
            }
        }

        /// Writes a kept program record as `who` at `self.desk` and returns its record id.
        pub fn put_program(&mut self, key: KeyHandle, script: &str, tag: &str) -> Id {
            let put = PutRecordInput {
                kind: Name::new("memory.record"),
                text: script.to_owned(),
                fields: BTreeMap::new(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: tag.as_bytes().to_vec(),
                occurred: None,
            };
            let frame = ActInput {
                place: Some(self.desk),
                args: postcard::to_allocvec(&put).expect("put record encodes"),
                ..ActInput::default()
            };
            let (bytes, _) = proofs_host::done(
                self.vault.call(Some(key), PUT_RECORD, frame, self.desk),
                &PUT_RECORD,
            );
            let key: RowKey = proofs_host::decode(&bytes);
            Id::from_stored(&key.key).expect("record id")
        }

        /// Saves a callable skill as `who` at `self.desk`, admits it as the Owner, and returns its skill id.
        pub fn put_skill(&mut self, key: KeyHandle, name: &str, script: &str) -> Id {
            let skill_md = format!(
                "---\nname: {name}\ndescription: Watch skill {name}.\nrole: callable\ncall:\n  reference: watch.py\n  arguments: {{}}\n  returns: \"string\"\n---\nRun watch.py.\n"
            );
            let save = SaveArgs {
                file: skill_md,
                files: vec![FilePart {
                    path: "watch.py".to_owned(),
                    bytes: script.as_bytes().to_vec(),
                }],
                protected: false,
                shipped_by: None,
                written_from: Vec::new(),
            };
            let saved: Saved =
                self.vault
                    .done_by(Some(key), pack_skills::verbs::SAVE, &save, self.desk);
            if saved.state != forms_skills::SkillState::InUse {
                let admit = VersionArgs {
                    skill: saved.skill,
                    replaced_by: None,
                };
                let ans = self
                    .vault
                    .owner_answer(pack_skills::verbs::ADMIT, &admit, self.desk);
                self.vault
                    .done_or_confirmed(ans, &pack_skills::verbs::ADMIT);
            }
            saved.skill
        }

        pub fn arm_watch(
            &mut self,
            key: KeyHandle,
            words: &str,
            when: Trigger,
            program: WatchProgram,
            imports: Vec<Name>,
            value: Option<&str>,
        ) -> TimerSet {
            let args = ArmWatchArgs {
                words: words.to_owned(),
                when,
                program,
                imports,
                language: WatchLanguage::Python,
                value: value.map(str::to_owned),
            };
            self.vault
                .done_by(Some(key), verbs::ARM_WATCH, &args, self.desk)
        }

        pub fn read(&mut self, timer: Id) -> TimerSeen {
            self.vault.done_by(
                Some(self.resident.key),
                verbs::READ,
                &TimerRef { timer },
                self.desk,
            )
        }

        pub fn list(&mut self) -> TimerList {
            self.vault
                .done_by(Some(self.resident.key), verbs::LIST, &(), self.desk)
        }

        /// Calls `verb` as `who` with an explicit `for_whom` on the Gate request.
        pub fn call_for<T: Serialize>(
            &mut self,
            key: KeyHandle,
            for_whom: Holder,
            verb: Name,
            args: &T,
        ) -> core_gate::types::CallAnswer {
            self.vault.machine.later(10);
            let call = CallId::of(&[b"watch-for-whom", &self.vault.now().to_le_bytes()]);
            let presented = self.vault.proof_of(call, &key);
            let frame = ActInput {
                args: postcard::to_allocvec(args).expect("args encode"),
                ..ActInput::default()
            };
            self.vault.host().call(CallReq {
                call,
                verb,
                input: frame.encode(),
                presented,
                for_whom: Some(for_whom),
                place: self.desk,
            })
        }
    }

    /// A minimal pack whose job does NOT declare `runs_armers_program`, used to prove that
    /// non-declared jobs cannot arm a program row, cannot call `run_armers_program` or
    /// `call_as_caller`, and fire strictly under the pack's own Grant only.
    pub mod plain_job_probe {
        use super::*;

        pub const PROBE_PACK: Name = Name::new("probe");
        pub const PROBE_KIND: Name = Name::new("probe.item");
        pub const PROBE_EFFECT: Name = Name::new("probe.rows");
        pub const PROBE_ARM: Name = Name::new("probe.arm");
        pub const PROBE_ARM_PROGRAM: Name = Name::new("probe.arm_program");
        pub const PROBE_FIRE: Name = Name::new("probe.fire");
        pub const PROBE_OWN_READ: Name = Name::new("probe.own_read");

        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub struct ArmProbeArgs {
            pub due_at: Moment,
            pub program: Option<RowKey>,
        }

        #[derive(Default)]
        pub struct ProbeLog {
            pub run_armers_program_word: Mutex<Option<Name>>,
            pub call_as_caller_word: Mutex<Option<Name>>,
            pub notes_list_word: Mutex<Option<Name>>,
            pub own_read_ok: Mutex<Option<bool>>,
        }

        pub fn probe_declaration() -> Declaration {
            let mut d = Declaration::new(PROBE_PACK, Version::new(0, 1, 0));
            d.body = BodyForm::Compiled;
            d.kinds = vec![KindDecl::new(PROBE_KIND, PROBE_KIND, Shape::Table)];
            d.effects = vec![EffectDecl {
                name: PROBE_EFFECT,
                guarded: false,
            }];
            let fx = [PROBE_EFFECT];
            d.verbs = vec![
                VerbDecl::write(
                    PROBE_ARM,
                    Name::new("probe.form.arm"),
                    Name::new("probe.form.nothing"),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &fx,
                ),
                VerbDecl::write(
                    PROBE_ARM_PROGRAM,
                    Name::new("probe.form.arm"),
                    Name::new("probe.form.nothing"),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &fx,
                ),
                VerbDecl::write(
                    PROBE_FIRE,
                    Name::new("probe.form.occ"),
                    Name::new("probe.form.nothing"),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &fx,
                ),
                VerbDecl::read(
                    PROBE_OWN_READ,
                    Name::new("probe.form.nothing"),
                    Name::new("probe.form.nothing"),
                ),
            ];
            // Deliberately WITHOUT `.runs_armers_program()`.
            d.jobs = vec![
                JobDecl::new(PROBE_FIRE, When::PerArming)
                    .at_its_subject()
                    .under_power(PROBE_FIRE)
                    .may_be_taken_again(),
            ];
            d.grant_asked = GrantAsked {
                powers: [PROBE_FIRE, PROBE_OWN_READ, powers::READ]
                    .into_iter()
                    .collect(),
            };
            d.words = Words {
                error_words: vec![Name::new("probe.bad_input")],
                ..Words::default()
            };
            d
        }

        pub struct ProbeBody {
            decl: Declaration,
            log: Arc<ProbeLog>,
        }

        impl ProbeBody {
            pub fn new(log: Arc<ProbeLog>) -> Self {
                Self {
                    decl: probe_declaration(),
                    log,
                }
            }
        }

        impl CompiledBody for ProbeBody {
            fn pin(&self) -> Pin {
                self.decl.pin()
            }

            fn call(
                &self,
                name: &Name,
                cx: &ActContext,
                _view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, core_pack_api::base::register::Refusal> {
                if *name == PROBE_OWN_READ {
                    return Ok(Answer {
                        output: postcard::to_allocvec(&()).expect("unit"),
                        ..Answer::default()
                    });
                }
                if *name == PROBE_ARM || *name == PROBE_ARM_PROGRAM {
                    let decl = self
                        .decl
                        .verbs
                        .iter()
                        .find(|v| v.name == *name)
                        .expect("verb");
                    let frame = core_pack_api::read_input(decl, &cx.place, input)?;
                    let args: ArmProbeArgs = postcard::from_bytes(&frame.args).map_err(|_| {
                        core_pack_api::base::register::Refusal::new(
                            Name::new("probe.bad_input"),
                            "bad probe args",
                        )
                    })?;
                    let key = RowKey::new(PROBE_KIND, cx.act.to_stored().to_vec());
                    let draft =
                        Draft::in_form(key.clone(), PROBE_KIND, cx.place, &true).expect("draft");
                    let ans = Answer {
                        output: postcard::to_allocvec(&()).expect("unit"),
                        batch: Batch::new().put(draft),
                        ..Answer::default()
                    };
                    return Ok(if *name == PROBE_ARM_PROGRAM {
                        ans.arming_program(
                            PROBE_FIRE,
                            key,
                            args.due_at,
                            args.program.expect("program key"),
                        )
                    } else {
                        ans.arming(PROBE_FIRE, key, args.due_at)
                    });
                }
                if *name == PROBE_FIRE {
                    let prog_res = core.run_armers_program(&ArmersProgramCall {
                        input: b"{}".to_vec(),
                        imports: vec![memo::LIST],
                        language: ArmersProgramLanguage::Python,
                    });
                    if let InnerCall::Refused(r) = prog_res {
                        *self.log.run_armers_program_word.lock().expect("lock") = Some(r.word);
                    }
                    let caller_res = core.call_as_caller(
                        &memo::LIST,
                        &ActInput {
                            args: postcard::to_allocvec(&ListArgs::default()).expect("args"),
                            ..ActInput::default()
                        }
                        .encode(),
                    );
                    if let InnerCall::Refused(r) = caller_res {
                        *self.log.call_as_caller_word.lock().expect("lock") = Some(r.word);
                    }
                    let notes_res = core.call_verb(
                        &memo::LIST,
                        &ActInput {
                            args: postcard::to_allocvec(&ListArgs::default()).expect("args"),
                            ..ActInput::default()
                        }
                        .encode(),
                    );
                    if let InnerCall::Refused(r) = notes_res {
                        *self.log.notes_list_word.lock().expect("lock") = Some(r.word);
                    }
                    let own_res = core.call_verb(
                        &PROBE_OWN_READ,
                        &ActInput {
                            args: postcard::to_allocvec(&()).expect("unit"),
                            ..ActInput::default()
                        }
                        .encode(),
                    );
                    *self.log.own_read_ok.lock().expect("lock") =
                        Some(matches!(own_res, InnerCall::Done(_)));
                    return Ok(Answer {
                        output: postcard::to_allocvec(&()).expect("unit"),
                        ..Answer::default()
                    });
                }
                Err(core_pack_api::base::register::Refusal::new(
                    Name::new("probe.bad_input"),
                    "unknown verb",
                ))
            }

            fn hook(
                &self,
                _hook: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _point: &HookPoint,
            ) -> Result<Vec<HookOutcome>, core_pack_api::base::register::Refusal> {
                Ok(Vec::new())
            }
        }
    }

    /// Minimal pack declaring a `runs_armers_program` job whose arming verb deliberately has NO
    /// body-level `for_whom != actor` check, used to prove the Gate's own `arming.rs` check refuses
    /// `for_whom != holder` with `gate.arm_refused`.
    pub mod arming_gate_probe {
        use super::*;

        pub const GPROBE_PACK: Name = Name::new("gprobe");
        pub const GPROBE_KIND: Name = Name::new("gprobe.item");
        pub const GPROBE_EFFECT: Name = Name::new("gprobe.rows");
        pub const GPROBE_ARM: Name = Name::new("gprobe.arm");
        pub const GPROBE_FIRE: Name = Name::new("gprobe.fire");

        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub struct ArmGateProbeArgs {
            pub due_at: Moment,
            pub program: RowKey,
        }

        pub fn declaration() -> Declaration {
            let mut d = Declaration::new(GPROBE_PACK, Version::new(0, 1, 0));
            d.body = BodyForm::Compiled;
            d.kinds = vec![KindDecl::new(GPROBE_KIND, GPROBE_KIND, Shape::Table)];
            d.effects = vec![EffectDecl {
                name: GPROBE_EFFECT,
                guarded: false,
            }];
            let fx = [GPROBE_EFFECT];
            d.verbs = vec![
                VerbDecl::write(
                    GPROBE_ARM,
                    Name::new("gprobe.form.arm"),
                    Name::new("gprobe.form.nothing"),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &fx,
                ),
                VerbDecl::write(
                    GPROBE_FIRE,
                    Name::new("gprobe.form.occ"),
                    Name::new("gprobe.form.nothing"),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &fx,
                ),
            ];
            d.jobs = vec![
                JobDecl::new(GPROBE_FIRE, When::PerArming)
                    .at_its_subject()
                    .under_power(GPROBE_FIRE)
                    .may_be_taken_again()
                    .runs_armers_program(),
            ];
            d.grant_asked = GrantAsked {
                powers: [GPROBE_FIRE, powers::READ].into_iter().collect(),
            };
            d.words = Words {
                error_words: vec![Name::new("gprobe.bad_input")],
                ..Words::default()
            };
            d
        }

        pub struct Body {
            decl: Declaration,
        }

        impl Body {
            pub fn new() -> Self {
                Self {
                    decl: declaration(),
                }
            }
        }

        impl CompiledBody for Body {
            fn pin(&self) -> Pin {
                self.decl.pin()
            }

            fn call(
                &self,
                name: &Name,
                cx: &ActContext,
                _view: &dyn View,
                input: &[u8],
                _core: &dyn CoreCalls,
            ) -> Result<Answer, core_pack_api::base::register::Refusal> {
                if *name == GPROBE_ARM {
                    let decl = self
                        .decl
                        .verbs
                        .iter()
                        .find(|v| v.name == *name)
                        .expect("verb");
                    let frame = core_pack_api::read_input(decl, &cx.place, input)?;
                    let args: ArmGateProbeArgs =
                        postcard::from_bytes(&frame.args).map_err(|_| {
                            core_pack_api::base::register::Refusal::new(
                                Name::new("gprobe.bad_input"),
                                "bad probe args",
                            )
                        })?;
                    let key = RowKey::new(GPROBE_KIND, cx.act.to_stored().to_vec());
                    let draft =
                        Draft::in_form(key.clone(), GPROBE_KIND, cx.place, &true).expect("draft");
                    return Ok(Answer {
                        output: postcard::to_allocvec(&()).expect("unit"),
                        batch: Batch::new().put(draft),
                        ..Answer::default()
                    }
                    .arming_program(
                        GPROBE_FIRE,
                        key,
                        args.due_at,
                        args.program,
                    ));
                }
                Ok(Answer {
                    output: postcard::to_allocvec(&()).expect("unit"),
                    ..Answer::default()
                })
            }

            fn hook(
                &self,
                _hook: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _point: &HookPoint,
            ) -> Result<Vec<HookOutcome>, core_pack_api::base::register::Refusal> {
                Ok(Vec::new())
            }
        }
    }
}

#[test]
fn a_watch_that_says_nothing_three_times_then_wake_wakes_once_and_hands_its_value_on() {
    use pack_timers::forms::{WatchAnswer, WatchProgram};
    use watch_support::WatchHome;

    let mut home = WatchHome::with_extra(true, |b| b);
    home.vault.never_ask_for_reversible_work();
    let script_id = home.put_program(home.resident.key, "# count_then_wake 4\n", "watch-count");
    let first = home.vault.now() + HOUR;
    let armed = home.arm_watch(
        home.resident.key,
        "count to four",
        every(HOUR, first),
        WatchProgram::Record { record: script_id },
        Vec::new(),
        None,
    );

    // Three firings that say "nothing": nobody woken, value carried from firing to firing,
    // and `timers.list` (the one read of a place) shows the watch's last answer each time.
    for expected in ["1", "2", "3"] {
        home.vault.tick_after(HOUR);
        assert!(
            wakes_in(&mut home.vault).is_empty(),
            "no wake on nothing #{expected}"
        );
        let listed = home.list();
        let entry = listed
            .timers
            .iter()
            .find(|t| t.timer == armed.timer)
            .expect("watch is on the place's list");
        let watch = entry.watch.as_ref().expect("watch fields shown on list");
        assert_eq!(watch.value.as_deref(), Some(expected));
        assert_eq!(watch.last_answer, Some(WatchAnswer::Nothing));
    }

    // Fourth firing: says "wake" with words and hands on value "4".
    home.vault.tick_after(HOUR);
    let wakes = wakes_in(&mut home.vault);
    assert_eq!(wakes.len(), 1, "woken once: {wakes:?}");
    assert_eq!(wakes[0].agent, home.resident.person.0);
    // The wake itself is still the pack's own act under the pack's own Grant.
    assert_eq!(wakes[0].woken_by, pack_holder(&PACK).id);
    assert_eq!(
        wakes[0].from,
        Some(RowKey::by_id(TABLE_ENTITY, armed.timer))
    );

    let seen = home.read(armed.timer);
    let watch = seen.watch.expect("watch fields");
    assert_eq!(watch.value.as_deref(), Some("4"));
    assert_eq!(
        watch.last_answer,
        Some(WatchAnswer::Wake {
            words: "reached 4".to_owned(),
        })
    );
    // `timers.list` shows the exact same last answer.
    let listed = home.list();
    let listed_watch = listed
        .timers
        .iter()
        .find(|t| t.timer == armed.timer)
        .and_then(|t| t.watch.as_ref())
        .expect("watch in list");
    assert_eq!(listed_watch.last_answer, watch.last_answer);

    // Every firing received the previous firing's carried value in exact order.
    let handed = home.fence.seen_values.lock().expect("lock").clone();
    assert_eq!(
        handed,
        vec![
            None,
            Some("1".to_owned()),
            Some("2".to_owned()),
            Some("3".to_owned()),
        ]
    );
}

#[test]
fn a_missing_watch_row_refuses_the_firing_before_the_program_runs() {
    refused_watch_firing(None);
}

#[test]
fn a_corrupt_watch_row_refuses_the_firing_before_the_program_runs() {
    refused_watch_firing(Some(vec![0xff]));
}

fn refused_watch_firing(state: Option<Vec<u8>>) {
    use core_pack_api::rows::store::{Change, Op, View};
    use pack_timers::forms::WatchProgram;
    use pack_timers::kinds;
    use std::sync::atomic::Ordering;
    use watch_support::WatchHome;

    let mut home = WatchHome::with_extra(true, |b| b);
    home.vault.never_ask_for_reversible_work();
    let key = home.resident.key;
    let record = home.put_program(key, "# count_then_wake 4\n", "watch-state");
    home.arm_watch(
        key,
        "count to four",
        every(HOUR, home.vault.now() + HOUR),
        WatchProgram::Record { record },
        Vec::new(),
        Some("2"),
    );

    // Lose only the watch state, leaving the plan and its pending occurrence intact.
    home.vault.close();
    let pending = {
        let (store, mut writer) = home.vault.machine.closed_store_with_writer();
        let view = store.snapshot();
        let (part, mut row) = view.scan(&kinds::WATCH, b"").pop().unwrap();
        let key = RowKey::new(kinds::WATCH, part);
        let op = match &state {
            Some(bytes) => {
                row.body = bytes.clone();
                Op::Put { key, row }
            }
            None => Op::Delete { key },
        };
        writer
            .apply(Change {
                expects: Vec::new(),
                ops: vec![op],
            })
            .unwrap();
        view.scan(&kinds::OCCURRENCE, b"")
    };
    home.vault.reopen();
    home.vault.machine.later(HOUR);
    let (_, refused) = home.vault.ticks_and_refusals(1);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].word, words::INPUT_UNREADABLE);
    assert_eq!(home.fence.runs.load(Ordering::SeqCst), 0);

    home.vault.close();
    let view = home.vault.machine.closed_store().snapshot();
    let stored = view.scan(&kinds::WATCH, b"").pop().map(|(_, row)| row.body);
    assert_eq!(stored, state);
    assert_eq!(view.scan(&kinds::OCCURRENCE, b""), pending);
}

#[test]
fn a_failing_watch_wakes_once_with_the_error_and_the_next_firing_runs() {
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_timers::forms::{WatchAnswer, WatchProgram};
    use watch_support::WatchHome;

    let mut home = WatchHome::with_extra(true, |b| b);
    home.vault.never_ask_for_reversible_work();
    // F, F, O, F: fails twice in a row (wakes only on 1st), recovers on 3rd, fails on 4th (new streak -> wakes again).
    let script_id = home.put_program(home.resident.key, "# fail_pattern F,F,O,F\n", "watch-fail");
    let first = home.vault.now() + HOUR;
    let armed = home.arm_watch(
        home.resident.key,
        "flaky check",
        every(HOUR, first),
        WatchProgram::Record { record: script_id },
        Vec::new(),
        Some("initial"),
    );

    // Firing 1: fails -> stays armed, wakes ONCE with the error, preserves carried value.
    home.vault.tick_after(HOUR);
    assert_eq!(wakes_in(&mut home.vault).len(), 1);
    let seen = home.read(armed.timer);
    assert_eq!(seen.state, State::Armed);
    assert!(seen.next_due.is_some(), "failing watch stays armed");
    let watch = seen.watch.expect("watch");
    assert_eq!(watch.value.as_deref(), Some("initial"));
    match &watch.last_answer {
        Some(WatchAnswer::Failed { error }) => {
            assert!(
                error.contains("upstream error at try 1"),
                "error text preserved: {error}"
            );
        }
        other => panic!("expected Failed answer, got {other:?}"),
    }

    // Firing 2: fails again (2nd in streak) -> runs, stays armed, does NOT wake a second time.
    home.vault.tick_after(HOUR);
    assert_eq!(
        home.fence.runs.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "second firing ran"
    );
    assert_eq!(
        wakes_in(&mut home.vault).len(),
        1,
        "no second wake during the same failure streak"
    );
    assert!(home.read(armed.timer).next_due.is_some());

    // Firing 3: succeeds -> resets streak, updates carried value, no wake.
    home.vault.tick_after(HOUR);
    assert_eq!(wakes_in(&mut home.vault).len(), 1);
    let seen = home.read(armed.timer);
    let watch = seen.watch.expect("watch");
    assert_eq!(watch.value.as_deref(), Some("ok-3"));
    assert_eq!(watch.last_answer, Some(WatchAnswer::Nothing));

    // Firing 4: fails again (new streak) -> wakes once more with the new error.
    home.vault.tick_after(HOUR);
    assert_eq!(
        wakes_in(&mut home.vault).len(),
        2,
        "first failure of a new streak wakes again"
    );
    match home.read(armed.timer).watch.and_then(|w| w.last_answer) {
        Some(WatchAnswer::Failed { error }) => {
            assert!(error.contains("upstream error at try 4"), "{error}");
        }
        other => panic!("expected Failed answer on 4th firing, got {other:?}"),
    }

    // Requirement 9: an act that asks a person is NOT answered by a firing (it waits, leaving an
    // open ask, and writes no note).
    home.vault
        .always_ask_for_effect(watch_support::memo::EFFECT_NOTE_ROWS);
    home.vault.give(
        Holder::person(home.resident.person),
        None,
        &[watch_support::memo::PUT],
        Reach::At(home.desk),
    );
    let asking_script = home.put_program(home.resident.key, "# put_note from watch\n", "watch-ask");
    let at = Moment(home.vault.now() + HOUR);
    let asking = home.arm_watch(
        home.resident.key,
        "asking watch",
        Trigger::At(at),
        WatchProgram::Record {
            record: asking_script,
        },
        vec![watch_support::memo::PUT],
        None,
    );
    home.vault.tick_after(HOUR);
    assert!(
        !home.vault.open_asks().is_empty(),
        "an act that asks a person waits and is not answered by the firing"
    );
    let notes: Vec<watch_support::memo::NoteSeen> = home.vault.owner(
        watch_support::memo::LIST,
        &watch_support::memo::ListArgs::default(),
        home.desk,
    );
    assert!(notes.is_empty(), "held write did not land during firing");
    match home.read(asking.timer).watch.and_then(|w| w.last_answer) {
        Some(WatchAnswer::Failed { error }) => {
            assert!(
                error.contains("approval"),
                "watch reports held approval: {error}"
            );
        }
        other => panic!("expected Failed on held approval, got {other:?}"),
    }
}

#[test]
fn a_watch_cannot_run_as_another_person() {
    use core_pack_api::decls::grant::Holder;
    use pack_timers::forms::{ArmWatchArgs, WatchLanguage, WatchProgram};
    use watch_support::WatchHome;

    let mut home = WatchHome::with_extra(true, |b| b);
    home.vault.never_ask_for_reversible_work();
    let other = home.vault.let_in_agent("other", Some(home.desk));
    home.vault.name_agent(other.person);

    // 1. Naming somebody else's kept program record is refused even in the same project.
    let residents_record = home.put_program(home.resident.key, "# count_then_wake 1\n", "res-rec");
    let at = Moment(home.vault.now() + HOUR);
    let steal_record = ArmWatchArgs {
        words: "steal record".to_owned(),
        when: Trigger::At(at),
        program: WatchProgram::Record {
            record: residents_record,
        },
        imports: Vec::new(),
        language: WatchLanguage::Python,
        value: None,
    };
    let ans = home
        .vault
        .call_as(&other.key, verbs::ARM_WATCH, &steal_record, home.desk);
    assert_eq!(refused(ans).word, words::NOT_YOUR_PROGRAM);

    // 2. Naming somebody else's skill is refused even after admission in the same project.
    let residents_skill = home.put_skill(
        home.resident.key,
        "res-watch-skill",
        "# count_then_wake 1\n",
    );
    let steal_skill = ArmWatchArgs {
        words: "steal skill".to_owned(),
        when: Trigger::At(at),
        program: WatchProgram::Skill {
            skill: residents_skill,
        },
        imports: Vec::new(),
        language: WatchLanguage::Python,
        value: None,
    };
    let ans = home
        .vault
        .call_as(&other.key, verbs::ARM_WATCH, &steal_skill, home.desk);
    assert_eq!(refused(ans).word, words::NOT_YOUR_PROGRAM);

    // 3. Arming a watch naming somebody else's Grant (`for_whom`) is refused by both the pack's
    //    `for_whom != actor` check (`timers.not_yours`) and the Gate's `arming.rs` `for_whom != holder`
    //    check (`gate.arm_refused`), even when `other` and `resident` both hold the power to arm.
    use core_pack_api::decls::grant::Reach;
    use core_pack_api::rows::memory::TABLE_RECORD;
    home.vault.give(
        Holder::person(other.person),
        None,
        &[verbs::ARM_WATCH],
        Reach::At(home.desk),
    );
    home.vault.give(
        Holder::person(home.resident.person),
        None,
        &[verbs::ARM_WATCH],
        Reach::At(home.desk),
    );
    let others_record = home.put_program(other.key, "# count_then_wake 1\n", "other-rec");
    let as_resident = ArmWatchArgs {
        words: "impersonate".to_owned(),
        when: Trigger::At(at),
        program: WatchProgram::Record {
            record: others_record,
        },
        imports: Vec::new(),
        language: WatchLanguage::Python,
        value: None,
    };
    let ans = home.call_for(
        other.key,
        Holder::person(home.resident.person),
        verbs::ARM_WATCH,
        &as_resident,
    );
    assert_eq!(refused(ans).word, words::NOT_YOURS);

    // Exercise the Gate's `core/core-gate/src/call/arming.rs` `for_whom != holder` check directly
    // via a `runs_armers_program` probe pack whose arming verb has no body-level `for_whom` check.
    {
        use watch_support::arming_gate_probe::{
            ArmGateProbeArgs, Body as ProbeBody, GPROBE_ARM, declaration as probe_decl,
        };
        let mut probe_home =
            WatchHome::with_extra(true, |b| b.with_pack(probe_decl(), ProbeBody::new()));
        probe_home.vault.install(&probe_decl());
        probe_home.vault.never_ask_for_reversible_work();
        let probe_other = probe_home
            .vault
            .let_in_agent("other", Some(probe_home.desk));
        probe_home.vault.name_agent(probe_other.person);
        for who in [probe_other.person, probe_home.resident.person] {
            probe_home.vault.give(
                Holder::person(who),
                None,
                &[GPROBE_ARM],
                Reach::At(probe_home.desk),
            );
        }
        let prog_id =
            probe_home.put_program(probe_other.key, "# count_then_wake 1\n", "gprobe-rec");
        let args = ArmGateProbeArgs {
            due_at: Moment(probe_home.vault.now() + HOUR),
            program: RowKey::by_id(TABLE_RECORD, prog_id),
        };
        // Acting for `resident`: refused by `arming.rs`'s `for_whom != holder` check.
        let ans = probe_home.call_for(
            probe_other.key,
            Holder::person(probe_home.resident.person),
            GPROBE_ARM,
            &args,
        );
        assert_eq!(refused(ans).word, core_gate::call::words::ARM_REFUSED);
        // Acting for themself with the same Grants and program succeeds, proving no missing power.
        let _: () =
            probe_home
                .vault
                .done_by(Some(probe_other.key), GPROBE_ARM, &args, probe_home.desk);
    }

    // 4. Nobody else can pause, change, resume or disarm an armed watch.
    let armed = home.arm_watch(
        home.resident.key,
        "residents own watch",
        Trigger::At(at),
        WatchProgram::Record {
            record: residents_record,
        },
        Vec::new(),
        None,
    );
    let ans = home.vault.call_as(
        &other.key,
        verbs::PAUSE,
        &TimerRef { timer: armed.timer },
        home.desk,
    );
    assert_eq!(refused(ans).word, words::NOT_YOURS);

    // Only the resident's single legitimate watch stands and fires as the resident.
    let list = home.list();
    assert_eq!(list.timers.len(), 1);
    assert_eq!(list.timers[0].armer, home.resident.person.0);
}

#[test]
fn a_read_the_armer_holds_works_in_a_watch_though_the_pack_does_not_hold_it() {
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_timers::forms::{WatchAnswer, WatchProgram};
    use watch_support::WatchHome;
    use watch_support::memo::{self, PutArgs, PutOutput};

    let mut home = WatchHome::with_extra(false, |b| b);
    home.vault.never_ask_for_reversible_work();

    // Verify `timers` does NOT hold `memo.note.list` in its own declaration or Grant.
    assert!(
        !declaration().grant_asked.powers.contains(&memo::LIST),
        "pack-timers must not widen its own Grant"
    );

    // Owner writes a note at `desk`; only `resident` (not `pack-timers`) is granted `memo.note.list`.
    let _: PutOutput = home.vault.owner(
        memo::PUT,
        &PutArgs {
            text: "heron on the roof".to_owned(),
        },
        home.desk,
    );
    home.vault.give(
        Holder::person(home.resident.person),
        None,
        &[memo::LIST],
        Reach::At(home.desk),
    );

    // Exercise a callable skill of the armer's (`WatchProgram::Skill`) reading a verb the armer
    // holds and `timers` does not.
    let skill_id = home.put_skill(home.resident.key, "watch-notes", "# list_notes_wake\n");
    let at = Moment(home.vault.now() + HOUR);
    let armed = home.arm_watch(
        home.resident.key,
        "watch notes via skill",
        Trigger::At(at),
        WatchProgram::Skill { skill: skill_id },
        vec![memo::LIST],
        None,
    );

    home.vault.tick_after(HOUR);
    let wakes = wakes_in(&mut home.vault);
    assert_eq!(wakes.len(), 1, "watch read the note and woke its armer");
    assert_eq!(wakes[0].agent, home.resident.person.0);
    assert_eq!(wakes[0].woken_by, pack_holder(&PACK).id);
    let watch = home.read(armed.timer).watch.expect("watch");
    assert_eq!(
        watch.last_answer,
        Some(WatchAnswer::Wake {
            words: "saw: heron on the roof".to_owned(),
        })
    );
    assert_eq!(watch.value.as_deref(), Some("heron on the roof"));
}

#[test]
fn a_read_the_pack_holds_and_the_armer_does_not_is_refused_in_a_watch() {
    use core_pack_api::decls::grant::Reach;
    use pack_timers::forms::WatchProgram;
    use watch_support::{WatchHome, memo};

    let mut home = WatchHome::with_extra(false, |b| b);
    home.vault.never_ask_for_reversible_work();

    // Give the `timers` pack itself `memo.note.list` at `desk`, while `resident` does NOT hold it
    // (nor does `resident` hold `dispatch.wake`, which `timers` holds in its own Grant).
    home.vault.give(
        pack_holder(&PACK),
        None,
        &[memo::LIST],
        Reach::At(home.desk),
    );

    let read_notes = home.put_program(
        home.resident.key,
        "# call_and_record memo.note.list\n",
        "try-pack-read",
    );
    let call_wake = home.put_program(
        home.resident.key,
        "# call_and_record dispatch.wake\n",
        "try-pack-wake",
    );
    let at = Moment(home.vault.now() + HOUR);
    let w_notes = home.arm_watch(
        home.resident.key,
        "try pack read",
        Trigger::At(at),
        WatchProgram::Record { record: read_notes },
        vec![memo::LIST],
        None,
    );
    let w_wake = home.arm_watch(
        home.resident.key,
        "try pack wake",
        Trigger::At(at),
        WatchProgram::Record { record: call_wake },
        vec![Name::new("dispatch.wake")],
        None,
    );

    home.vault.tick_after(HOUR);

    // Neither pack power leaked to the watch program: both calls were refused `grant.missing_power`.
    assert_eq!(
        home.read(w_notes.timer)
            .watch
            .and_then(|w| w.value)
            .as_deref(),
        Some("refused:grant.missing_power")
    );
    assert_eq!(
        home.read(w_wake.timer)
            .watch
            .and_then(|w| w.value)
            .as_deref(),
        Some("refused:grant.missing_power")
    );
    let recorded = home.fence.recorded_calls.lock().expect("lock").clone();
    assert!(
        recorded.contains(&(memo::LIST, "refused:grant.missing_power".to_owned())),
        "pack's read was refused to the armer's program: {recorded:?}"
    );
    assert!(
        recorded.contains(&(
            Name::new("dispatch.wake"),
            "refused:grant.missing_power".to_owned(),
        )),
        "pack's dispatch.wake was refused to the armer's program: {recorded:?}"
    );
    assert!(
        wakes_in(&mut home.vault).is_empty(),
        "neither watch woke anybody"
    );
}

#[test]
fn a_power_taken_from_the_armer_between_two_firings_is_refused_at_the_next_and_wakes_the_armer_once()
 {
    use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
    use pack_timers::forms::{WatchAnswer, WatchProgram};
    use watch_support::WatchHome;
    use watch_support::memo::{self, PutArgs, PutOutput};

    let mut home = WatchHome::with_extra(false, |b| b);
    home.vault.never_ask_for_reversible_work();

    let _: PutOutput = home.vault.owner(
        memo::PUT,
        &PutArgs {
            text: "morning tea".to_owned(),
        },
        home.desk,
    );
    let read_grant = home.vault.give_of_kind(
        Holder::person(home.resident.person),
        None,
        &[memo::LIST],
        Reach::At(home.desk),
        GrantKind::Ordinary,
    );

    let script = home.put_program(
        home.resident.key,
        "# list_notes_nothing\n",
        "watch-revoke-between",
    );
    let first = home.vault.now() + HOUR;
    let armed = home.arm_watch(
        home.resident.key,
        "poll notes",
        every(HOUR, first),
        WatchProgram::Record { record: script },
        vec![memo::LIST],
        None,
    );

    // Firing 1: armer holds `memo.note.list` -> succeeds with "nothing", updates value, no wake.
    home.vault.tick_after(HOUR);
    assert!(wakes_in(&mut home.vault).is_empty());
    let seen = home.read(armed.timer);
    let watch = seen.watch.expect("watch");
    assert_eq!(watch.value.as_deref(), Some("saw: morning tea"));
    assert_eq!(watch.last_answer, Some(WatchAnswer::Nothing));

    // Take the power away from the armer between the two firings.
    home.vault.take_back(read_grant);

    // Firing 2: Grant is read AT THE FIRING -> `memo.note.list` is refused `grant.missing_power`,
    // watch fails, stays armed, and wakes the armer ONCE with the error.
    home.vault.tick_after(HOUR);
    assert_eq!(
        wakes_in(&mut home.vault).len(),
        1,
        "woken once when the power is gone"
    );
    let seen = home.read(armed.timer);
    assert!(
        seen.next_due.is_some(),
        "watch stays armed after power refusal"
    );
    let watch = seen.watch.expect("watch");
    assert_eq!(
        watch.value.as_deref(),
        Some("saw: morning tea"),
        "carried value preserved on failure"
    );
    match &watch.last_answer {
        Some(WatchAnswer::Failed { error }) => {
            assert!(
                error.contains("grant.missing_power"),
                "error names the refusal: {error}"
            );
        }
        other => panic!("expected Failed with grant.missing_power, got {other:?}"),
    }

    // Firing 3: still refused, still in the same failure streak -> does NOT wake a second time.
    home.vault.tick_after(HOUR);
    assert_eq!(
        wakes_in(&mut home.vault).len(),
        1,
        "still only woken once for the streak"
    );
}

#[test]
fn a_job_without_the_declaration_fires_under_the_packs_grant_only() {
    use core_pack_api::decls::grant::{Holder, Reach};
    use core_pack_api::rows::memory::TABLE_RECORD;
    use watch_support::plain_job_probe::{
        ArmProbeArgs, PROBE_ARM, PROBE_ARM_PROGRAM, PROBE_OWN_READ, ProbeBody, ProbeLog,
        probe_declaration,
    };
    use watch_support::{WatchHome, memo};

    let log = std::sync::Arc::new(ProbeLog::default());
    let log_for_body = log.clone();
    let mut home = WatchHome::with_extra(false, |b| {
        b.with_pack(probe_declaration(), ProbeBody::new(log_for_body))
    });
    home.vault.install(&probe_declaration());
    home.vault.never_ask_for_reversible_work();

    // Give `resident` both `memo.note.list` and the probe's arming verbs, while `probe` does NOT
    // hold `memo.note.list` (only its own `probe.fire`, `probe.own_read`, `memory.read`).
    home.vault.give(
        Holder::person(home.resident.person),
        None,
        &[memo::LIST, PROBE_ARM, PROBE_ARM_PROGRAM, PROBE_OWN_READ],
        Reach::At(home.desk),
    );

    let prog_id = home.put_program(home.resident.key, "# list_notes_wake\n", "probe-prog");
    let at = Moment(home.vault.now() + HOUR);

    // 1. A job without `runs_armers_program` CANNOT arm with `Answer::arming_program`.
    let ans = home.vault.call_as(
        &home.resident.key,
        PROBE_ARM_PROGRAM,
        &ArmProbeArgs {
            due_at: at,
            program: Some(RowKey::by_id(TABLE_RECORD, prog_id)),
        },
        home.desk,
    );
    assert_eq!(refused(ans).word, core_gate::call::words::ARM_REFUSED);

    // 2. Armed normally, its firing runs under the pack's own Grant ONLY:
    //    - `run_armers_program` is refused `gate.not_armers_program_job`,
    //    - `call_as_caller` is refused `gate.not_caller_program_verb`,
    //    - `memo.note.list` (held by resident, not by probe) is refused `grant.missing_power`,
    //    - `probe.own_read` (held by probe's own Grant) succeeds.
    let _: () = home.vault.done_by(
        Some(home.resident.key),
        PROBE_ARM,
        &ArmProbeArgs {
            due_at: at,
            program: None,
        },
        home.desk,
    );
    home.vault.tick_after(HOUR);

    assert_eq!(
        *log.run_armers_program_word.lock().expect("lock"),
        Some(core_pack_api::words::NOT_ARMERS_PROGRAM_JOB)
    );
    assert_eq!(
        *log.call_as_caller_word.lock().expect("lock"),
        Some(core_pack_api::words::NOT_CALLER_PROGRAM_VERB)
    );
    assert_eq!(
        *log.notes_list_word.lock().expect("lock"),
        Some(Name::new("grant.missing_power"))
    );
    assert_eq!(*log.own_read_ok.lock().expect("lock"), Some(true));
}

/// Stored shape of `timers.watch` rows, used in tests to inspect `consecutive_failures` directly.
#[derive(Debug, Serialize, Deserialize)]
struct StoredWatchRow {
    value: Option<String>,
    last_answer: Option<pack_timers::forms::WatchAnswer>,
    consecutive_failures: u32,
}

fn read_stored_watch_row(vault: &mut Vault, timer: Id) -> StoredWatchRow {
    let key = RowKey::new(
        pack_timers::kinds::WATCH,
        [timer.to_stored().as_slice(), b"/watch"].concat(),
    );
    vault
        .rows_and_reopen()
        .into_iter()
        .find(|(k, _)| *k == key)
        .expect("timers.watch row stands")
        .1
        .read_in_form::<StoredWatchRow>()
        .expect("timers.watch row decodes")
}

#[test]
fn a_held_wake_answered_later_hands_back_the_programs_answer_and_records_the_wake_once() {
    use pack_timers::forms::{WatchAnswer, WatchProgram};
    use std::sync::atomic::Ordering;
    use watch_support::WatchHome;

    // Under an Owner's row that holds the pack's wakes, `dispatch.wake` is held for the Owner's
    // approval while the watch's carried program answer waits in Gate.
    let mut home = WatchHome::with_extra(true, |b| b);
    home.vault.always_ask_for_effect_of(
        pack_agent_dispatch::effects::RUN_ROWS,
        pack_holder(&PACK).id,
    );
    let script_id = home.put_program(home.resident.key, "# count_then_wake 1\n", "held-wake");

    // 1. Confirmed at a later moment (T2 > T1 > due): the firing run again hands the program the
    //    exact same input as its first run (`at` = T1, the moment of the firing), receives the
    //    carried program answer without re-running, counts zero failures, sets `woken: true`, and
    //    wakes the armer once.
    let due1 = Moment(home.vault.now() + HOUR);
    let armed1 = home.arm_watch(
        home.resident.key,
        "wake after approval",
        Trigger::At(due1),
        WatchProgram::Record { record: script_id },
        Vec::new(),
        None,
    );
    // Fire slightly late so `due != fired_at` as well as `fired_at != T2`.
    home.vault.tick_after(HOUR + 30_000);
    let fired_at = home.vault.now();
    assert_eq!(home.vault.open_asks().len(), 1, "dispatch.wake ask is open");
    assert!(
        wakes_in(&mut home.vault).is_empty(),
        "not woken before Owner approves"
    );
    assert_eq!(home.fence.runs.load(Ordering::SeqCst), 1);
    assert_eq!(
        *home.fence.seen_at.lock().expect("seen_at"),
        vec![fired_at],
        "first run received the moment of the firing, not due"
    );

    // Advance the clock to a strictly later moment T2, then confirm the held ask.
    home.vault.machine.later(10_000);
    home.vault.confirm_the_one_open_ask();

    assert_eq!(
        home.fence.runs.load(Ordering::SeqCst),
        1,
        "carried program answer handed back on run_again without re-running the program"
    );
    let wakes = wakes_in(&mut home.vault);
    assert_eq!(wakes.len(), 1, "armer woken once: {wakes:?}");
    assert_eq!(wakes[0].agent, home.resident.person.0);
    let seen1 = home.read(armed1.timer);
    let watch1 = seen1.watch.expect("watch fields");
    assert_eq!(
        watch1.last_answer,
        Some(WatchAnswer::Wake {
            words: "reached 1".to_owned(),
        })
    );
    assert_eq!(watch1.value.as_deref(), Some("1"));
    let last1 = seen1.last.expect("firing recorded");
    assert!(last1.woken, "woken: true after confirm");
    let raw1 = read_stored_watch_row(&mut home.vault, armed1.timer);
    assert_eq!(raw1.consecutive_failures, 0, "no failure counted");
    assert_eq!(raw1.value.as_deref(), Some("1"));
    assert_eq!(raw1.last_answer, watch1.last_answer);

    // 2. Refused at a later moment: nothing new is woken, `woken: false`, and no false error is
    //    written (the program's carried Wake answer and value stay intact with zero failures).
    let due2 = Moment(home.vault.now() + HOUR);
    let armed2 = home.arm_watch(
        home.resident.key,
        "wake refused later",
        Trigger::At(due2),
        WatchProgram::Record { record: script_id },
        Vec::new(),
        None,
    );
    home.vault.tick_after(HOUR + 20_000);
    assert_eq!(home.vault.open_asks().len(), 1, "second wake ask is open");
    assert_eq!(home.fence.runs.load(Ordering::SeqCst), 2);

    home.vault.machine.later(10_000);
    home.vault.refuse_the_one_open_ask();
    home.vault.ticks(8);

    assert_eq!(
        home.fence.runs.load(Ordering::SeqCst),
        2,
        "carried program answer handed back on refused run_again without re-running"
    );
    assert_eq!(
        wakes_in(&mut home.vault).len(),
        1,
        "refused ask wakes nobody"
    );
    let seen2 = home.read(armed2.timer);
    let watch2 = seen2.watch.expect("watch fields");
    assert_eq!(
        watch2.last_answer,
        Some(WatchAnswer::Wake {
            words: "reached 1".to_owned(),
        }),
        "no false error written when wake ask is refused"
    );
    assert_eq!(watch2.value.as_deref(), Some("1"));
    let last2 = seen2.last.expect("firing recorded");
    assert!(!last2.woken, "woken: false when wake ask is refused");
    let raw2 = read_stored_watch_row(&mut home.vault, armed2.timer);
    assert_eq!(
        raw2.consecutive_failures, 0,
        "no failure counted on refusal"
    );
}

#[test]
fn a_held_firing_whose_program_read_a_row_erased_before_the_answer_is_dropped_and_hands_nothing_back()
 {
    use core_gate::core_body::part_a::memory::{REDACT, Redaction};
    use core_gate::effect::words::ENVELOPE_CHANGED;
    use core_gate::kinds::TABLE_WAITING;
    use core_gate::tick::TickBudget;
    use core_gate::types::CallAnswer;
    use core_pack_api::ActInput;
    use core_pack_api::rows::memory::TABLE_RECORD;
    use pack_timers::forms::WatchProgram;
    use proofs_host::Reply;
    use watch_support::WatchHome;
    use watch_support::memo::{self, PutArgs, PutOutput};

    let waiting_rows = |vault: &mut Vault| -> Vec<RowKey> {
        vault
            .rows_and_reopen()
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| k.table == TABLE_WAITING)
            .collect()
    };

    // Case 1: Erase the read row BEFORE the erase sweep drains, then answer the wake ask.
    {
        let mut home = WatchHome::with_extra(true, |b| b);
        home.vault.always_ask_for_effect_of(
            pack_agent_dispatch::effects::RUN_ROWS,
            pack_holder(&PACK).id,
        );
        let secret = "ERASE_SECRET_771";
        let put: PutOutput = home.vault.done_by(
            Some(home.resident.key),
            memo::PUT,
            &PutArgs {
                text: secret.to_owned(),
            },
            home.desk,
        );
        let note_key = RowKey::by_id(TABLE_RECORD, put.note);

        let script_id = home.put_program(home.resident.key, "# list_notes_wake\n", "erase-watch");
        let due = Moment(home.vault.now() + HOUR);
        let armed = home.arm_watch(
            home.resident.key,
            "reads note then wakes",
            Trigger::At(due),
            WatchProgram::Record { record: script_id },
            vec![memo::LIST],
            None,
        );

        home.vault.tick_after(HOUR);
        let asks = home.vault.open_asks();
        let [wake_ask] = asks.as_slice() else {
            panic!("expected one open wake ask, got {asks:?}");
        };
        assert!(
            waiting_rows(&mut home.vault)
                .iter()
                .any(|k| k.key.ends_with(b"/program")),
            "carried program answer sits in gate.waiting"
        );

        // Erase the note and run exactly 1 tick step so `memory.erase` lands its erase mark
        // (WORK_SETTLED) BEFORE `WORK_ERASE_SWEEP` / `JOB_ERASE_SWEEP` drains.
        home.vault.erase_confirmed(&note_key, home.desk);
        home.vault.machine.later(1_000);
        let erase_step = home.vault.host().tick(TickBudget { max_steps: 1 });
        assert!(erase_step.refused.is_empty(), "{:?}", erase_step.refused);
        assert!(
            waiting_rows(&mut home.vault)
                .iter()
                .any(|k| k.key.ends_with(b"/program")),
            "sweep has not drained yet: waiting program row still stands"
        );

        // Answer the wake ask and run 2 tick steps: step 1 resumes `dispatch.wake`, step 2 calls
        // `run_again` BEFORE the erase sweep can run. `run_again` itself must drop the firing.
        let _ = home.vault.answer_ask_with(wake_ask, Reply::ApproveOnce);
        home.vault.machine.later(1_000);
        let resume_steps = home.vault.host().tick(TickBudget { max_steps: 2 });
        assert!(
            resume_steps
                .refused
                .iter()
                .any(|r| r.word == ENVELOPE_CHANGED),
            "run_again drops the firing with ENVELOPE_CHANGED before sweep: {:?}",
            resume_steps.refused
        );
        assert!(
            waiting_rows(&mut home.vault).is_empty(),
            "run_again removed the waiting row and its carried program answer"
        );

        let seen = home.read(armed.timer);
        let watch = seen.watch.expect("watch fields");
        assert_eq!(
            watch.last_answer, None,
            "nothing of erased row reached watch last_answer"
        );
        assert_eq!(
            watch.value, None,
            "nothing of erased row reached watch value"
        );
        assert_eq!(seen.last, None, "dropped firing wrote no firing outcome");
        let held_tables = home.vault.tables_holding(secret.as_bytes());
        assert!(
            !held_tables
                .iter()
                .any(|t| t.starts_with("timers.") || t.starts_with("gate.waiting")),
            "erased secret absent from timers.* and gate.waiting: {held_tables:?}"
        );
        home.vault.reopen();

        // Drain the rest of the erase sweep cleanly and confirm the watch and erased note stay clean.
        let _ = home.vault.ticks_and_refusals(8);
        let seen_after = home.read(armed.timer);
        let watch_after = seen_after.watch.expect("watch fields");
        assert_eq!(watch_after.last_answer, None);
        assert_eq!(watch_after.value, None);
        let held_after = home.vault.tables_holding(secret.as_bytes());
        assert!(
            !held_after.iter().any(|t| t.starts_with("timers.")
                || t.starts_with("gate.waiting")
                || t.starts_with("memory.record")),
            "erased secret gone from timers.*, gate.waiting and memory.record after sweep: {held_after:?}"
        );
    }

    // Case 2: Redact the read row BEFORE `WORK_REDACTION_SWEEP` drains, then answer the wake ask.
    {
        let mut home = WatchHome::with_extra(true, |b| b);
        home.vault.always_ask_for_effect_of(
            pack_agent_dispatch::effects::RUN_ROWS,
            pack_holder(&PACK).id,
        );
        let secret = "REDACT_SECRET_882";
        let put: PutOutput = home.vault.done_by(
            Some(home.resident.key),
            memo::PUT,
            &PutArgs {
                text: secret.to_owned(),
            },
            home.desk,
        );
        let note_key = RowKey::by_id(TABLE_RECORD, put.note);

        let script_id = home.put_program(home.resident.key, "# list_notes_wake\n", "redact-watch");
        let due = Moment(home.vault.now() + HOUR);
        let armed = home.arm_watch(
            home.resident.key,
            "reads note then wakes (redact)",
            Trigger::At(due),
            WatchProgram::Record { record: script_id },
            vec![memo::LIST],
            None,
        );

        home.vault.tick_after(HOUR);
        let asks = home.vault.open_asks();
        let [wake_ask] = asks.as_slice() else {
            panic!("expected one open wake ask, got {asks:?}");
        };
        assert!(
            waiting_rows(&mut home.vault)
                .iter()
                .any(|k| k.key.ends_with(b"/program")),
            "carried program answer sits in gate.waiting"
        );

        // Redact the note WITHOUT draining `WORK_REDACTION_SWEEP`.
        let before_asks: Vec<_> = home.vault.open_asks().into_iter().map(|a| a.ask).collect();
        let redact_frame = ActInput {
            place: Some(home.desk),
            args: postcard::to_allocvec(&Redaction {
                key: note_key,
                text: "[redacted]".to_owned(),
            })
            .expect("redaction encodes"),
            ..ActInput::default()
        };
        match home.vault.owner_frame(REDACT, redact_frame, home.desk) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => {
                let opened: Vec<_> = home
                    .vault
                    .open_asks()
                    .into_iter()
                    .filter(|a| !before_asks.contains(&a.ask))
                    .collect();
                let [redact_ask] = opened.as_slice() else {
                    panic!("expected one redact ask, got {opened:?}");
                };
                let _ = home.vault.answer_ask_with(redact_ask, Reply::ApproveOnce);
                home.vault.machine.later(1_000);
                let step = home.vault.host().tick(TickBudget { max_steps: 1 });
                assert!(step.refused.is_empty(), "{:?}", step.refused);
            }
            other => panic!("unexpected memory.redact answer: {other:?}"),
        }
        assert!(
            waiting_rows(&mut home.vault)
                .iter()
                .any(|k| k.key.ends_with(b"/program")),
            "redaction sweep has not drained yet: waiting program row still stands"
        );

        // Answer the wake ask and run 2 steps: WORK_SETTLED then WORK_INNER_DECIDED (`run_again`),
        // which both precede `WORK_REDACTION_SWEEP` in `MARKERS`.
        let _ = home.vault.answer_ask_with(wake_ask, Reply::ApproveOnce);
        home.vault.machine.later(1_000);
        let resume_steps = home.vault.host().tick(TickBudget { max_steps: 2 });
        assert!(
            resume_steps
                .refused
                .iter()
                .any(|r| r.word == ENVELOPE_CHANGED),
            "run_again drops the firing with ENVELOPE_CHANGED before redaction sweep: {:?}",
            resume_steps.refused
        );
        assert!(
            waiting_rows(&mut home.vault).is_empty(),
            "run_again removed the waiting row and its carried program answer"
        );

        let seen = home.read(armed.timer);
        let watch = seen.watch.expect("watch fields");
        assert_eq!(
            watch.last_answer, None,
            "nothing of redacted row reached watch last_answer"
        );
        assert_eq!(
            watch.value, None,
            "nothing of redacted row reached watch value"
        );
        assert_eq!(seen.last, None, "dropped firing wrote no firing outcome");
        let held_tables = home.vault.tables_holding(secret.as_bytes());
        assert!(
            !held_tables
                .iter()
                .any(|t| t.starts_with("timers.") || t.starts_with("gate.waiting")),
            "redacted secret absent from timers.* and gate.waiting: {held_tables:?}"
        );
        home.vault.reopen();

        let _ = home.vault.ticks_and_refusals(8);
        let seen_after = home.read(armed.timer);
        let watch_after = seen_after.watch.expect("watch fields");
        assert_eq!(watch_after.last_answer, None);
        assert_eq!(watch_after.value, None);
    }
}
