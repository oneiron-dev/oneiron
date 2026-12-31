//! One boxed lead turn of the house clock. The trusted profile's `harness_protocol` alone chooses it. The shipped kit
//! (company.rs) keeps its box, its hooks and its relay: here the clock's turn is handed to it, and its end is told
//! apart. The journal then says:
//!
//! - `complete`: the answered pair stands, one opening that its own end completed with the decision's words;
//! - `stopped`, `deadline`: the clock ended the turn;
//! - `refused`: the provider had no capacity, as [`unanswered`] proves it. The input is held until its reset;
//! - `unavailable`: the harness was never started;
//! - `unknown`: anything else. The clock never runs that input again.
//!
//! Work after a turn is for an answered pair alone. A request the vault holds is not that turn's work: the next tick
//! hands it on, as it does for Claude, however the turn ended. No outcome posts a word in the lead's name.

#[path = "company.rs"]
mod company;

use super::guard::{self, Cause};
use super::record::{Decision, Held, Request, Store};
use super::{ClockResult, Control, InvalidProfile, ModelEntry, Profile, SECOND, Wake};
use super::{definition, fresh_name, handoff, place, stopping, time, turn, valid};
use company::{BoxTurn, Run};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Instant, SystemTime};

/// How a turn without an answered pair, or with one, left its box. Only a refusal carries a reset, and only
/// [`unanswered`] makes one.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum End {
    Complete { turn: String },
    Refused { reset_ms: u64 },
    Unavailable,
    Unknown,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Outcome {
    code: Option<i32>,
    signal: Option<i32>,
    end: End,
}

/// What the profile itself must say. The box takes its model from a chosen entry, and its kit knows no table.
pub(super) fn validate(p: &Profile) -> ClockResult<()> {
    let boxed = p.uses_box();
    valid(!boxed || (p.entries.is_some() && p.native.is_none() && p.table.is_none()))
}

/// The lead's own attachment (its door, place, room, key and program), for every model the profile can choose. The
/// clock asks before it admits, and again before it takes.
pub(super) fn installed(p: &Profile) -> ClockResult<()> {
    attached(p, p.entries.as_deref().ok_or(InvalidProfile)?)
}

/// The same for every model of `list`: a bound definition names its own.
pub(super) fn attached(p: &Profile, list: &[ModelEntry]) -> ClockResult<()> {
    if !p.uses_box() {
        return Ok(());
    }
    let turn = p.turn(&fresh_name(), "installed", None);
    for entry in list {
        let kit = kit(&turn, &entry.args[1], &[]).ok_or(InvalidProfile)?;
        kit.validate_attachment().map_err(|_| InvalidProfile)?;
    }
    Ok(())
}

/// The clock's turn as the kit's. The kit binds the place as the lead's record spells it, so that text goes on once it
/// is seen to name the profile's own place.
fn kit(t: &turn::Turn, model: &str, opening_lines: &[String]) -> Option<BoxTurn> {
    let made = fs::read_to_string(t.lead_key.with_added_extension("made")).ok()?;
    let spelled = made.lines().find_map(|line| line.strip_prefix("place="))?;
    (place(spelled).ok()? == place(&t.place).ok()?).then(|| BoxTurn {
        program: t.program.clone(),
        harness: t.harness.clone(),
        new: t.new.clone(),
        seats: t.seats.clone(),
        lead_key: t.lead_key.clone(),
        views: Vec::new(),
        place: spelled.into(),
        room: t.room.clone(),
        thread: t.thread.clone(),
        answers: t.answers.clone(),
        lead: t.lead.clone(),
        session: t.session.clone(),
        model: model.into(),
        choices: opening_lines.join("\n"),
        task: t.task.clone(),
    })
}

/// The guard's private runner: one opening, one print that goes on with the profile's conversation, one end.
pub(super) fn run(
    t: &turn::Turn,
    launch: &turn::TurnLaunch,
    allow_exec: &mut dyn FnMut() -> bool,
) -> Outcome {
    let model = launch.model.as_deref().unwrap_or_default();
    let mut run = Run {
        conversation: Some(&t.resume),
        ..Run::default()
    };
    let Some(kit) = kit(t, model, &launch.opening_lines) else {
        return Outcome {
            code: None,
            signal: None,
            end: End::Unavailable,
        };
    };
    let out = company::run_boxed_as(&kit, &mut run, allow_exec);
    let end = match out.kept_turn {
        Some(turn) => End::Complete { turn },
        None => unanswered(&run, out.code, wall_ms()),
    };
    Outcome {
        code: out.code,
        signal: out.signal,
        end,
    }
}

fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(u64::MAX, |d| d.as_millis() as u64)
}

/// The end of a turn with no answered pair. A box that never started attempted nothing. A capacity refusal is proved
/// only by both sides: the harness, which left by itself, says so and names the reset; and the supervisor saw no tool
/// asked for, no decision, and the opening and the workspace unchanged, so nothing of the input was worked on. All else
/// is unknown.
fn unanswered(run: &Run<'_>, code: Option<i32>, now_ms: u64) -> End {
    if !run.launched.load(Ordering::Acquire) {
        return End::Unavailable;
    }
    let untouched = code.is_some() && !run.worked.load(Ordering::Acquire);
    run.unanswered
        .as_deref()
        .filter(|_| untouched)
        .and_then(|report| reset(report, now_ms))
        .map_or(End::Unknown, |reset_ms| End::Refused { reset_ms })
}

/// The longest rest a provider may name, its monthly window.
const LONGEST_REST_MS: u64 = 31 * 86_400 * 1000;

/// A capacity refusal in the print's report, in pack-model-routing's words for one: a rate limit or a spent quota, and
/// the reset moments the provider named, in seconds since 1970. As there, the first still ahead counts.
#[derive(Deserialize)]
struct Refusal {
    status: String,
    resets_at: Vec<u64>,
}

fn reset(report: &[u8], now_ms: u64) -> Option<u64> {
    let refusal: Refusal = serde_json::from_slice(report).ok()?;
    let capacity = matches!(refusal.status.as_str(), "rate_limited" | "quota_spent");
    let ahead = refusal
        .resets_at
        .iter()
        .filter_map(|secs| secs.checked_mul(1000))
        .find(|ms| *ms > now_ms)?;
    (capacity && ahead - now_ms <= LONGEST_REST_MS).then_some(ahead)
}

/// What a runner killed by a stop could not take away: its scratch folder, and the live mark for which a later start
/// would post an end in the lead's name.
pub(super) fn tidy(lead_key: &Path, session: &str) {
    crate::hook::close_open(lead_key, session);
    let _ = fs::remove_dir_all(company::scratch(session));
}

/// The same for the last attempt of a clock that was itself killed.
pub(super) fn tidy_last(p: &Profile, store: &Store) {
    let last = store
        .events()
        .iter()
        .rev()
        .find_map(|e| e["session"].as_str());
    if p.uses_box()
        && let Some(session) = last
    {
        tidy(&p.lead_key, session);
    }
}

pub(super) fn finish(
    p: &Profile,
    store: &mut Store,
    c: &Control,
    session: &str,
    o: guard::Outcome,
    ended: Option<super::native::Ended>,
) -> ClockResult<()> {
    if o.cause == Cause::Denied && o.status.is_none() {
        store.close(session, "stopped-before-run", None, None, None)?;
        return Ok(());
    }
    let elapsed_ms = o.elapsed.as_millis() as u64;
    let clean = o.status.is_some_and(|s| s.success()) && !o.killed;
    let report = serde_json::from_slice::<Outcome>(&o.report).ok();
    let (code, signal, end) = match report.filter(|_| clean) {
        Some(r) => (r.code, r.signal, r.end),
        None => (None, None, End::Unknown),
    };
    let (word, beside) = match (o.cause, &end) {
        (Cause::Stopped | Cause::Denied, _) => super::stopped_by(ended),
        (Cause::Deadline, _) => ("deadline", None),
        (Cause::Exited, End::Refused { reset_ms }) => {
            store.refuse(session, code, elapsed_ms, *reset_ms)?;
            return Ok(());
        }
        (Cause::Exited, End::Complete { .. }) => ("complete", None),
        (Cause::Exited, End::Unavailable) => ("unavailable", None),
        (Cause::Exited, End::Unknown) => ("unknown", None),
    };
    let answered = word == "complete";
    let swept = if answered {
        handoff::after_turn(p, store, c)
    } else {
        Ok(())
    };
    let turn = match &end {
        End::Complete { turn } => Some(turn.as_str()),
        _ => None,
    };
    store.finish_beside(session, word, code, signal, Some(elapsed_ms), turn, beside)?;
    swept
}

impl Profile {
    /// The held input's next attempt, at the clock's first tick from its reset on: there is no other timer. The stop, the
    /// limits, the lead's key, its bound definition and its kit are asked as before any launch. Nothing is taken: the
    /// refused attempt's take was this input's one take.
    pub(super) fn retry(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        read: &Wake,
        held: &Held,
    ) -> ClockResult<()> {
        let Some(original) = read.live() else {
            return Ok(());
        };
        if time()?.wall_ms < held.reset_ms {
            return Ok(());
        }
        let fresh = match self.fresh_within(false, 2 * SECOND) {
            Ok(Some(w)) => w,
            Ok(None) | Err(InvalidProfile) => return Ok(()),
            Err(e) => return Err(e),
        };
        let after_read = Instant::now();
        let Some(c) = fresh
            .live()
            .filter(|c| c.stop_revision == original.stop_revision)
        else {
            return Ok(());
        };
        let req = self.request_again(held, c, fresh.takes);
        let control = (c.stop_revision.as_str(), c.deadline_s);
        let now = time()?;
        if !store.would_admit(&req, &now)? {
            store.retry(held, &req, now, control)?;
            return Ok(());
        }
        let own = match self.lead_within(SECOND, Profile::lead_ready) {
            Ok(Some(own)) => own,
            Ok(None) | Err(InvalidProfile) => return Ok(()),
            Err(e) => return Err(e),
        };
        // A boxed refusal left the opening unchanged. It, not today's wake,
        // names the conversation this input belongs to, even after a restart.
        let reply = if self.uses_box() {
            let previous = self.turn(&held.session, &held.reason, None);
            let Ok(Some(open)) = self.session_opening(&previous) else {
                return Ok(());
            };
            let row = &open["row"];
            row["thread"].as_str().map(|thread| super::ThreadReply {
                thread: thread.to_owned(),
                answers: row["answers"].as_str().map(str::to_owned),
            })
        } else {
            None
        };
        if stopping() || after_read.elapsed() >= SECOND || self.installed().is_err() {
            return Ok(());
        }
        if store.retry(held, &req, time()?, control)? != Decision::Admit {
            return Ok(());
        }
        let mut resolved =
            definition::resolve_again(own.as_ref(), self.entries.as_deref(), &held.choice);
        resolved.reply = reply;
        resolved.prior_stop = fresh.stop_turn.clone();
        resolved.opening_lines.extend(self.carried(store)?);
        self.run(profile_arg, store, &req, c, &held.reason, &resolved)
    }

    fn request_again(&self, held: &Held, c: &Control, takes: u64) -> Request {
        Request {
            session: fresh_name(),
            call: held.call.clone(),
            lead: self.lead.clone(),
            carrier: self.carrier.clone(),
            due_token: held.due_token.clone(),
            reason: held.reason.clone(),
            prior_takes: takes,
            gap_s: c.gap_s,
            per_hour: c.per_hour,
            busy: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::record::{StartEntry, Time};
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;
    use std::fs::Permissions;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::sync::atomic::AtomicBool;
    use std::thread;
    use std::time::Duration;

    const GAP_S: u64 = 5;
    const CAP: usize = 3;
    const HOUR_MS: u64 = 3_600_000;
    const CONTROL: (&str, u64) = ("stop", 60);

    /// How an attempt left the clock, `Killed` with whether its harness had started.
    #[derive(Clone, Copy, Debug)]
    enum Left {
        Answered,
        Refused(u64),
        Unknown,
        BeforeRun,
        Killed(bool),
    }

    fn left() -> impl Strategy<Value = Left> {
        prop_oneof![
            Just(Left::Answered),
            (1..120_000u64).prop_map(Left::Refused),
            Just(Left::Unknown),
            Just(Left::BeforeRun),
            any::<bool>().prop_map(Left::Killed),
        ]
    }

    /// The journal beside the plainest account of it: what is owed and from when, what was served, what was billed.
    struct Lab {
        root: tempfile::TempDir,
        store: Option<Store>,
        now: u64,
        sessions: u64,
        takes: u64,
        owed: Option<(String, u64)>,
        served: BTreeSet<String>,
        billed: Vec<u64>,
        spaced: Option<u64>,
    }

    impl Lab {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            super::super::record::create_dir(&root.path().join("vault")).unwrap();
            let mut lab = Self {
                root,
                store: None,
                now: HOUR_MS,
                sessions: 0,
                takes: 0,
                owed: None,
                served: BTreeSet::new(),
                billed: Vec::new(),
                spaced: None,
            };
            lab.reopen();
            lab
        }

        fn store(&mut self) -> &mut Store {
            self.store.as_mut().unwrap()
        }

        /// The clock died and a fresh process reads what it left.
        fn reopen(&mut self) {
            self.store = None;
            let mut store = Store::open_clock(self.root.path(), "vault", "world", "room").unwrap();
            assert!(store.recover(Some(self.takes)).unwrap());
            self.store = Some(store);
        }

        fn time(&self) -> Time {
            Time {
                elapsed_ms: self.now,
                wall_ms: self.now,
                boot_id: "boot".into(),
            }
        }

        fn request(&self, session: &str, call: &str) -> Request {
            Request {
                session: session.into(),
                call: call.into(),
                lead: "lead".into(),
                carrier: "carrier".into(),
                due_token: "due".into(),
                reason: "order".into(),
                prior_takes: self.takes,
                gap_s: GAP_S,
                per_hour: CAP as u64,
                busy: false,
            }
        }

        fn admissible(&self) -> bool {
            let hour = self.billed.iter().filter(|at| self.now - **at < HOUR_MS);
            let spaced = self.spaced.is_none_or(|at| self.now - at >= GAP_S * 1000);
            hour.count() < CAP && spaced
        }

        fn step(&mut self, left: Left) -> Result<(), TestCaseError> {
            let held = self.store().held("lead").unwrap();
            let owed = held.as_ref().map(|h| (h.call.clone(), h.reset_ms));
            prop_assert_eq!(&owed, &self.owed);
            prop_assert_eq!(self.store().held("another").unwrap(), None);
            self.sessions += 1;
            let session = format!("session-{}", self.sessions);
            let call = owed.map_or_else(|| format!("call-{}", self.sessions), |(call, _)| call);
            let (req, time) = (self.request(&session, &call), self.time());
            let admitted = match &held {
                Some(held) => {
                    let (used, at) = (self.request(&held.session, &call), self.time());
                    let again = self.store().retry(held, &used, at, CONTROL);
                    prop_assert!(!matches!(again, Ok(Decision::Admit)), "a used session");
                    let early = self.now < held.reset_ms;
                    let retried = self.store().retry(held, &req, time, CONTROL);
                    let admitted = matches!(retried, Ok(Decision::Admit));
                    prop_assert_eq!(admitted, !early && self.admissible());
                    admitted
                }
                None => {
                    let decision = self.store().admit_with(&req, time, Some(CONTROL)).unwrap();
                    prop_assert_eq!(decision == Decision::Admit, self.admissible());
                    decision == Decision::Admit
                }
            };
            if !admitted {
                return Ok(());
            }
            if held.is_none() {
                self.takes += 1;
                let (takes, receipt) = (self.takes, format!("receipt-{}", self.takes));
                self.store()
                    .won(&session, takes, &receipt, "order")
                    .unwrap();
            }
            self.end(&session, call, held.is_some(), left)
        }

        fn end(
            &mut self,
            session: &str,
            call: String,
            retried: bool,
            left: Left,
        ) -> Result<(), TestCaseError> {
            match left {
                Left::BeforeRun => {
                    let store = self.store();
                    store
                        .close(session, "stopped-before-run", None, None, None)
                        .unwrap();
                    return Ok(());
                }
                Left::Killed(false) => {
                    self.reopen();
                    return Ok(());
                }
                _ => {}
            }
            let (now, time) = (self.now, self.time());
            self.store()
                .start_with(session, time, &StartEntry::default())
                .unwrap();
            if let Left::Refused(rest) = left {
                self.store()
                    .refuse(session, Some(1), 5, now + rest)
                    .unwrap();
                self.owed = Some((call, now + rest));
                if retried {
                    self.spaced = Some(now);
                }
                return Ok(());
            }
            match left {
                Left::Answered => self
                    .store()
                    .finish(session, "complete", Some(0), None, Some(5), Some("turn"))
                    .unwrap(),
                Left::Killed(_) => self.reopen(),
                _ => self
                    .store()
                    .finish(session, "unknown", None, None, Some(5), None)
                    .unwrap(),
            }
            prop_assert!(
                self.served.insert(call),
                "an input ran again after an attempt that may have worked"
            );
            self.billed.push(now);
            self.spaced = Some(now);
            self.owed = None;
            Ok(())
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

        /// The law of a held input, over any history of waits, ends and deaths of the clock: only an input whose last
        /// run was refused is owed; it runs again from its reset on, under a session of its own and with no second
        /// take; no other input runs twice; and neither limit counts a refused start.
        #[test]
        fn only_a_refused_input_runs_again(steps in prop::collection::vec((0..90_000u64, left()), 1..12)) {
            let mut lab = Lab::new();
            for (wait, left) in steps {
                lab.now += wait;
                lab.step(left)?;
            }
            lab.reopen();
            let held = lab.store().held("lead").unwrap();
            prop_assert_eq!(held.map(|h| (h.call, h.reset_ms)), lab.owed);
        }
    }

    #[test]
    fn a_refusal_needs_both_sides() {
        let now = 1_000_000_000_000;
        let refused: &[u8] = br#"{"status":"rate_limited","resets_at":[7,1000000060,1000000900]}"#;
        let end = |launched, worked, report: Option<&[u8]>, code| {
            let run = Run {
                conversation: None,
                launched: AtomicBool::new(launched),
                worked: AtomicBool::new(worked),
                unanswered: report.map(<[u8]>::to_vec),
            };
            unanswered(&run, code, now)
        };
        let reset_ms = 1_000_000_060_000;
        for code in [0, 1] {
            assert_eq!(
                end(true, false, Some(refused), Some(code)),
                End::Refused { reset_ms }
            );
        }
        assert_eq!(end(false, false, None, None), End::Unavailable);
        for doubtful in [
            end(true, true, Some(refused), Some(1)),
            end(true, false, None, Some(1)),
            end(true, false, Some(refused), None),
        ] {
            assert_eq!(doubtful, End::Unknown);
        }
        for report in [
            r#"{"status":"SUCCESS","resets_at":[1000000060]}"#,
            r#"{"status":"rate_limited"}"#,
            r#"{"status":"rate_limited","resets_at":[]}"#,
            r#"{"status":"rate_limited","resets_at":[1000000000]}"#,
            r#"{"status":"quota_spent","resets_at":[1002678401]}"#,
            r#"{"status":"quota_spent","resets_at":[18446744073709551615]}"#,
            r#"{"status":"rate_limited","resets_at":[1000000060]} and more"#,
            "rate_limited until 1000000060",
        ] {
            assert_eq!(
                end(true, false, Some(report.as_bytes()), Some(1)),
                End::Unknown,
                "{report}"
            );
        }
    }

    /// The box can be written in with no tool. Whatever was done there, even what was undone again, the provider's
    /// refusal then proves nothing. What was only read leaves it a refusal.
    #[test]
    fn a_refusal_needs_the_workspace_as_it_was() {
        let end = |done: fn(&Path)| {
            let workspace = tempfile::tempdir().unwrap();
            let new = workspace.path();
            fs::create_dir(new.join("ledger")).unwrap();
            fs::write(new.join("ledger/page"), "one").unwrap();
            symlink("ledger", new.join("link")).unwrap();
            let report = br#"{"status":"rate_limited","resets_at":[1000000060]}"#;
            let run = Run {
                launched: AtomicBool::new(true),
                unanswered: Some(report.to_vec()),
                ..Run::default()
            };
            let found = company::check_tree(new).unwrap();
            // No box starts sooner, and the clock behind a file's times moves in steps.
            thread::sleep(Duration::from_millis(20));
            done(new);
            run.compare(new, found);
            unanswered(&run, Some(1), 1_000_000_000_000)
        };
        let reset_ms = 1_000_000_060_000;
        assert_eq!(
            end(|new| assert_eq!(fs::read(new.join("link/page")).unwrap(), b"one")),
            End::Refused { reset_ms }
        );
        let works: [(&str, fn(&Path)); 9] = [
            ("a file made", |new| {
                fs::write(new.join("ledger/next"), "").unwrap()
            }),
            ("a file removed", |new| {
                fs::remove_file(new.join("ledger/page")).unwrap()
            }),
            ("a file renamed", |new| {
                fs::rename(new.join("ledger/page"), new.join("ledger/leaf")).unwrap()
            }),
            ("other words, as many, at the old time", |new| {
                let page = new.join("ledger/page");
                let old = page.metadata().unwrap().modified().unwrap();
                fs::write(&page, "two").unwrap();
                let page = fs::File::options().append(true).open(page).unwrap();
                page.set_modified(old).unwrap();
            }),
            ("another mode", |new| {
                fs::set_permissions(new.join("ledger/page"), Permissions::from_mode(0o755)).unwrap()
            }),
            ("another target", |new| {
                fs::remove_file(new.join("link")).unwrap();
                symlink("nobody", new.join("link")).unwrap();
            }),
            ("a folder made", |new| {
                fs::create_dir(new.join("ledger/more")).unwrap()
            }),
            ("a file made and removed", |new| {
                fs::write(new.join("draft"), "").unwrap();
                fs::remove_file(new.join("draft")).unwrap();
            }),
            ("a tree no box would be given again", |new| {
                fs::hard_link(new.join("ledger/page"), new.join("alias")).unwrap()
            }),
        ];
        for (work, done) in works {
            assert_eq!(end(done), End::Unknown, "{work}");
        }
    }
}
