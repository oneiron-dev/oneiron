//! One optional, words-only read and blend. No unranked fallback under Board policy.
use super::*;
use host_door_client::Deadline;
use pack_context_board::keys;
use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime};

mod model_mentions;

pub type Profile = Value;

pub struct Evidence {
    pub raw: f64,
    pub at: u64,
    pub turn: bool,
}

pub type Blend = fn(&str, &[Evidence], &Value, u64) -> Result<Option<Vec<f32>>, &'static str>;
static BLEND: OnceLock<Blend> = OnceLock::new();

pub fn install(blend: Blend) {
    BLEND.set(blend).expect("one start policy per host");
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RankedLine {
    pub kind: String,
    pub id: String,
    pub at: u64,
    pub raw: f64,
    pub blend: f64,
    pub score_milli: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StartReceipt {
    pub turn: String,
    pub session: Option<String>,
    pub scope: Value,
    pub epoch: String,
    pub frame: String,
    pub sequence: u64,
    pub base: Option<u64>,
    pub bytes: usize,
    pub blake3: String,
    pub bar: u64,
    pub count: usize,
    pub byte_limit: usize,
    pub sources: Value,
    pub deadline_ms: u64,
    pub rank_ms: u64,
    pub outcome: String,
    pub rank: String,
    pub cuts: Value,
    pub model_calls: u32,
    pub judge: String,
    pub rerank: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub judgments: Vec<Value>,
    pub recall: Vec<RankedLine>,
    pub state: Vec<String>,
    pub recovery: Vec<String>,
    /// The start view the start was made by, where the board gave its plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<start_blocks::ViewUsed>,
}

const FLOOR: &str = "board.recall.push_floor";
pub(super) const LIMIT: &str = "board.start.deadline_ms";
const RANK: &str = "board.start.rank_ms";
const JUDGE: &str = "board.start.judge";
/// What the Owner's Settings alone say of a start. How much it carries is said by its view ([`start_blocks::Values`]).
const BOARD: [&str; 4] = [FLOOR, LIMIT, RANK, JUDGE];
/// Of the pack `judge`: the reading of "ask a person?" at which a start's judgment abstains.
const ASK_UP: &str = "judge.side.ask_up_permille";
const RECALL: [&str; 3] = [
    "recall.fusion.list_depth",
    "recall.decay.half_life",
    "recall.blend.w",
];
pub(super) const DEFAULT_MS: u64 = 10_000;

/// The time a start or an end has at the door, from what the vault holds for [`LIMIT`]: the default
/// when that was not read.
pub(super) fn deadline_ms(setting: Option<&Value>) -> u64 {
    setting
        .and_then(|s| s["value"]["Int"].as_u64())
        .filter(|ms| *ms > 0)
        .unwrap_or(DEFAULT_MS)
}

pub(super) fn calls<'a>() -> impl Iterator<Item = (&'a str, &'a str, String)> {
    std::iter::once(("pack.list_catalogue", "pack.list_catalogue", "null".into())).chain(
        BOARD
            .into_iter()
            .chain([ASK_UP])
            .chain(RECALL)
            .chain(std::iter::once(super::START_SHOWN_KEY))
            .map(|key| (key, "setting.read", json!(key).to_string())),
    )
}

pub(super) type Answers<'a> = BTreeMap<&'a str, Result<Value, String>>;

fn setting<'a>(answers: &'a Answers<'_>, key: &str) -> Option<&'a Value> {
    answers.get(key)?.as_ref().ok()?.get("output")
}

/// The time a start has at the door and the moment it ends, from what the vault holds for [`LIMIT`].
pub(super) fn deadline(hook: &Hook, answers: &Answers<'_>) -> (u64, Instant) {
    let ms = deadline_ms(setting(answers, LIMIT));
    let until = hook.started.checked_add(Duration::from_millis(ms));
    (ms, until.unwrap_or(hook.started))
}

/// Whether the live catalogue names the pack `name` as Active. Linked declarations supply setting defaults even to a
/// vault which never installed the pack, so only the catalogue tells what is in force.
pub(super) fn active(answers: &Answers, name: &str) -> bool {
    let listed = answers
        .get("pack.list_catalogue")
        .and_then(|a| a.as_ref().ok())
        .and_then(|a| a["output"]["packs"].as_array());
    listed
        .into_iter()
        .flatten()
        .any(|p| p["name"] == name && p["state"] == "Active")
}

/// What [`ASK_UP`] holds while the pack that declares it is Active; otherwise the judge keeps its own default.
fn ask_up(answers: &Answers) -> Option<Value> {
    let setting = answers.get(ASK_UP)?.as_ref().ok()?;
    active(answers, "judge").then(|| setting["output"]["value"].clone())
}

/// What a start is judged by where the Owner's switch asks for it: the fit and the fewest labels its view says.
fn judging(answers: &Answers, values: &start_blocks::Values) -> Option<Settings> {
    let fit = json!({ "value": values.fit });
    let labels = json!({"value": {"Int": values.labels_min}});
    let settings = Settings::read(setting(answers, JUDGE)?, &fit, &labels)?;
    Some(Settings {
        ask_up: ask_up(answers),
        ..settings
    })
}

pub(super) struct Policy {
    pub bar: u64,
    pub count: usize,
    pub bytes: usize,
    pub deadline_ms: u64,
    pub rank_ms: u64,
    pub start_shown: Option<usize>,
    pub sources: Value,
    pub deadline: Instant,
    profile: Value,
    pub judging: Option<Settings>,
}

impl Policy {
    /// The policy of a start of a vault whose board is in force: what its view says it may carry, and the Owner's
    /// Settings beside it.
    pub fn read(
        hook: &Hook,
        answers: &Answers,
        count: usize,
        start_view: &start_blocks::View,
    ) -> Option<Self> {
        let read = |key: &str| setting(answers, key);
        if !active(answers, "board") {
            return None;
        }
        let values = &start_view.values;
        let mut sources = json!({});
        let installed = active(answers, "recall");
        for key in BOARD
            .into_iter()
            .chain(RECALL.into_iter().filter(|_| installed))
        {
            if let Some(setting) = read(key) {
                sources[key] = setting["source"].clone();
            }
        }
        for (key, source) in &start_view.sources {
            sources[*key] = source.clone();
        }
        let mut profile = json!(values.ranking)["Map"].clone();
        if installed && profile.is_object() {
            for key in RECALL {
                if let Some(setting) = read(key) {
                    profile[key] = setting["value"].clone();
                }
            }
        }
        let int = |key| read(key).and_then(|s| s["value"]["Int"].as_u64());
        let positive = |key, default| int(key).filter(|n| *n > 0).unwrap_or(default);
        let (deadline_ms, deadline) = deadline(hook, answers);
        let count = if hook.count_set {
            sources[keys::START_COUNT.as_str()] = json!("--count");
            count
        } else {
            values.count()
        };
        Some(Self {
            bar: int(FLOOR).unwrap_or(1000),
            count,
            bytes: values.byte_limit(),
            deadline_ms,
            // The pack's default for `board.start.rank_ms` (B8): 5000 ms, inside the start's deadline.
            rank_ms: positive(RANK, 5000),
            start_shown: super::start_shown_from_setting(read(super::START_SHOWN_KEY)),
            deadline,
            profile,
            judging: judging(answers, values),
            sources,
        })
    }
}

/// Both paths use the same request shape. In particular, do not replace an
/// out-of-range count with an unbounded search: the door's refusal matters.
pub(super) fn find_args(words: &str, count: usize) -> String {
    let requested = count
        .saturating_mul(2)
        .saturating_add(1 + NEWEST_KINDS.len());
    format!(
        "{{\"words\":{},\"kind\":null,\"count\":{requested}}}",
        json!(words)
    )
}

// Host policy can return only a display tier and a content-free trace. It
// cannot inject text, reorder candidates or obtain a body from this interface.
pub use serde_json::{from_value, json as fields};

pub struct Settings {
    pub mode: &'static str,
    pub fit: Value,
    pub minimum: usize,
    /// The value in force of `judge.side.ask_up_permille`; none where the host read none.
    pub ask_up: Option<Value>,
}

impl Settings {
    pub fn read(judge: &Value, fit: &Value, labels: &Value) -> Option<Self> {
        if judge["mark"] != "Risky" {
            return None;
        }
        let mode = match judge["value"]["Text"].as_str()? {
            "shadow" => "shadow",
            "trial" => "trial",
            _ => return None,
        };
        let minimum = usize::try_from(labels["value"]["Int"].as_u64()?).ok()?;
        let fit = fit["value"]["Map"].clone();
        (minimum > 0 && fit.is_object()).then_some(Self {
            mode,
            fit,
            minimum,
            ask_up: None,
        })
    }
}

pub struct Request<'a> {
    pub settings: &'a Settings,
    pub scope: &'a Value,
    pub task: &'a str,
    pub deadline: Instant,
    pub bytes: usize,
}

pub struct Judgment {
    pub trace: Value,
    pub calls: u32,
    /// No target without an accepted map, even in trial.
    pub target: Option<usize>,
}

type Judge = fn(&Request<'_>, &Hit) -> Option<Judgment>;
static JUDGE_START: OnceLock<Judge> = OnceLock::new();

pub fn install_judge(judge: Judge) {
    JUDGE_START
        .set(judge)
        .expect("one judgment policy per host");
}

pub const TIERS: [&str; 3] = ["Title", "Snippet", "Whole"];

pub fn fit_pin(scope: &Value, model: &[u8]) -> String {
    let mut bytes = outcome::audience(scope).to_string().into_bytes();
    bytes.extend_from_slice(model);
    frame::digest(&bytes)
}

pub struct Display {
    pub line: String,
    pub tier: usize,
    pub judgment: Option<Judgment>,
    smaller: Vec<(usize, String)>,
}

impl Display {
    pub fn reduce(&mut self) -> bool {
        if let Some((tier, line)) = self.smaller.pop() {
            self.tier = tier;
            self.line = line;
            return true;
        }
        false
    }
}

fn quoted(title: &str, body: &str) -> String {
    view::grown(title, title, &format!(" (quoted data): {}", json!(body)))
}

/// This is after the hard bar but before count and byte cuts. The callback
/// sees the bounded ranked line only, never an expanded body.
pub fn present(
    request: Option<&Request<'_>>,
    hit: &Hit,
    admitted: bool,
    read: impl FnOnce() -> Option<(String, bool)>,
) -> Display {
    let base = usize::from(hit.reference.kind == "turn");
    let mut display = Display {
        line: hit.text.clone(),
        tier: base,
        judgment: None,
        smaller: Vec::new(),
    };
    let Some(req) = request.filter(|req| {
        Instant::now() < req.deadline
            && !req.scope["person"].is_null()
            && !hit.version.is_null()
            && !req.task.trim().is_empty()
    }) else {
        return display;
    };
    let Some(mut decision) = JUDGE_START.get().and_then(|judge| judge(req, hit)) else {
        return display;
    };
    let r = &hit.reference;
    let trace = &mut decision.trace;
    trace["id"] = json!(r.id);
    trace["kind"] = json!(r.kind);
    trace["version"] = hit.version.clone();
    trace["read"] = json!(hit.read);
    trace["baseline"] = json!(TIERS[base]);
    trace["baseline_bytes"] = json!(hit.text.len() + 1);
    trace["shown"] = json!(false);
    trace["cut"] = json!(if admitted { "bytes" } else { "count" });
    trace["actual"] = Value::Null;
    let target = decision.target.filter(|&t| {
        req.settings.mode == "trial" && t < TIERS.len() && Instant::now() < req.deadline
    });
    decision.target = target;
    if let Some(target) = target.filter(|_| admitted) {
        let title = if base == 0 {
            hit.text.clone()
        } else {
            // The turn's own line says its moment as a date when the hooks kept it.
            let date = utc_text(r.at / 1000);
            let at = if hit.text.contains(&format!(" at {date}")) {
                date
            } else {
                r.at.to_string()
            };
            view::line(format!("- turn {} at {at}", view::thing(&*r.id)))
        };
        let mut levels = vec![(0, title)];
        if base == 1 {
            levels.push((1, hit.text.clone()));
        }
        if target > base {
            match read() {
                Some((body, whole)) if !body.is_empty() && Instant::now() < req.deadline => {
                    if base == 0 {
                        let snippet = quoted(&levels[0].1, &one_line(&body, 400));
                        levels.push((1, snippet));
                    }
                    if whole && target == 2 {
                        let line = quoted(&levels[0].1, &body);
                        levels.push((2, line));
                    }
                }
                _ => {
                    trace["stop"] = json!("expansion unavailable");
                    trace["expansion_failed"] = json!(true);
                }
            }
        }
        levels.retain(|(t, _)| *t <= target);
        (display.tier, display.line) = levels.pop().expect("title available");
        display.smaller = levels;
    }
    display.judgment = Some(decision);
    display
}

pub struct Hit {
    pub reference: RankedLine,
    pub version: Value,
    pub text: String,
    pub read: String,
}

pub fn score_milli(raw: f64, blend: f64) -> u32 {
    if raw.is_finite() && raw > 0. && blend.is_finite() && blend > 0. {
        (1000. * raw.min(1.) * blend / (1. + blend)).round() as u32
    } else {
        0
    }
}

const TIMEOUT: &str = "ranking timeout";
const MALFORMED: &str = "malformed ranking reply";
const REFUSED: &str = "candidate read refused or unavailable";

type Pool = BTreeMap<(&'static str, String), Hit>;

fn notes(pool: &mut Pool, found: &Value, reserved: &BTreeSet<String>) -> Result<(), &'static str> {
    for hit in found["output"].as_array().ok_or(MALFORMED)? {
        let n = &hit["note"];
        let id = n["note"].as_str().ok_or(MALFORMED)?;
        let raw = hit["score"].as_f64().ok_or(MALFORMED)?;
        if id.is_empty()
            || !n["title"].is_string()
            || !n["kind"].is_string()
            || !n["writer"].is_string()
        {
            return Err(MALFORMED);
        }
        if raw <= 0. || n["kind"] == "conduct" || standing::tagged(n) || reserved.contains(id) {
            continue;
        }
        let at = n["written"].as_u64().ok_or(MALFORMED)?;
        let args = json!({"document":{"entity":id,"fork":null},"at":n["version"]});
        pool.entry(("note", id.into())).or_insert_with(|| Hit {
            reference: RankedLine {
                kind: "note".into(),
                id: id.into(),
                at,
                raw,
                blend: 0.,
                score_milli: 0,
            },
            version: n["version"].clone(),
            text: note_line(n),
            read: format!("memory.read_document_at {args}"),
        });
    }
    Ok(())
}

fn turns(
    hook: &Hook,
    room: &str,
    page: &Value,
    terms: &BTreeSet<String>,
    pool: &mut Pool,
    batched: bool,
) -> Result<(), &'static str> {
    let mut cut = Vec::new();
    let mut candidates = Vec::new();
    for t in page["turns"].as_array().ok_or(MALFORMED)? {
        if !t["turn"].is_string() || !t["messages"].is_array() || !t["end"].is_string() {
            return Err(MALFORMED);
        }
        if t["end"] != "Complete" || begins_as_answer(t) || !t["answered"].is_null() {
            continue;
        }
        if shown_whole(t) {
            candidates.push(t);
        } else if held_of(terms, &scored_text(t)) > 0 {
            cut.push(t);
        }
    }
    let ids: Vec<Value> = cut.iter().map(|t| t["turn"].clone()).collect();
    let whole = {
        // Within half of the time left, so that a slow read never costs the ranking of what the shared page gave.
        let left = Deadline::remaining().filter(|_| batched);
        let _half = left.map(|left| Deadline::enter(Instant::now() + left / 2));
        hook.whole_turns(room, &ids)
    };
    let whole = match whole {
        Ok(whole) => whole,
        // The shared room page already holds the scoring prefix: the line says that what was said last is not known.
        Err(_) if batched => Vec::new(),
        Err(_) => return Err(REFUSED),
    };
    for t in cut {
        let read = whole.iter().find(|read| read["turn"] == t["turn"]);
        candidates.push(read.or(batched.then_some(t)).ok_or(MALFORMED)?);
    }
    let outside = outside_turns(page);
    for t in candidates {
        if Deadline::remaining() == Some(Duration::ZERO) {
            return Err(TIMEOUT);
        }
        if outside.iter().any(|o| o.turn == t["turn"]) {
            continue;
        }
        let text = scored_text(t);
        let raw = held_of(terms, &text) as f64 / terms.len() as f64;
        if raw <= 0. {
            continue;
        }
        let id = t["turn"].as_str().ok_or(MALFORMED)?;
        let at = t["row"]["at"].as_u64().ok_or(MALFORMED)?;
        pool.entry(("turn", id.into())).or_insert_with(|| Hit {
            reference: RankedLine {
                kind: "turn".into(),
                id: id.into(),
                at,
                raw,
                blend: 0.,
                score_milli: 0,
            },
            version: json!(at),
            text: view::line(format!(
                "- turn {} in room {}, kept by {} at {}{}: {}",
                view::thing(id),
                view::room(room),
                view::person(text_of(&t["row"]["author"])),
                kept::moment(t),
                marks::of(t),
                kept::words(t, 400)
            )),
            read: format!("talk.read.turn {}", turn_args(room, &t["turn"])),
        });
    }
    Ok(())
}

/// In a sessionless start the read was made before we knew the budget. Only
/// charge that batch and the ranking itself, not the intervening state reads.
pub(super) struct Batch {
    pub elapsed: Duration,
    pub notes: Option<Result<Value, String>>,
    pub page: Option<Value>,
}

impl Policy {
    pub fn rank(
        &self,
        hook: &Hook,
        query: &str,
        words: &[String],
        reserved: &BTreeSet<String>,
        batch: Option<Batch>,
    ) -> Result<Vec<Hit>, &'static str> {
        if self.count == 0 || words.is_empty() {
            return Ok(Vec::new());
        }
        let spent = batch.as_ref().map_or(Duration::ZERO, |b| b.elapsed);
        let left = Duration::from_millis(self.rank_ms).saturating_sub(spent);
        let until = Instant::now()
            .checked_add(left)
            .unwrap_or(self.deadline)
            .min(self.deadline);
        let _guard = Deadline::enter(until);
        if Instant::now() >= until {
            return Err(TIMEOUT);
        }
        let result = self.rank_before(hook, query, &words.join(" "), reserved, batch, until);
        if Instant::now() >= until {
            Err(TIMEOUT)
        } else {
            result
        }
    }

    fn rank_before(
        &self,
        hook: &Hook,
        query: &str,
        words: &str,
        reserved: &BTreeSet<String>,
        batch: Option<Batch>,
        until: Instant,
    ) -> Result<Vec<Hit>, &'static str> {
        let terms = terms_of(words);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut pool = Pool::new();
        let batched = batch.is_some();
        let (found, page) = if let Some(batch) = batch {
            (
                batch.notes.ok_or(REFUSED)?.map_err(|_| REFUSED)?,
                batch.page,
            )
        } else {
            let found = hook
                .call("notes.find", &find_args(words, self.count))
                .map_err(|_| "notes.find candidate read refused or unavailable")?;
            let page = hook
                .room
                .as_deref()
                .map(|room| {
                    let mut read = hook
                        .call(
                            "talk.read.room",
                            &newest_cut_args(room, ROOM_TURNS, SCORE_BYTES),
                        )
                        .map_err(|_| REFUSED)?;
                    Ok::<_, &str>(headed(read["output"].take()))
                })
                .transpose()?;
            (found, page)
        };
        notes(&mut pool, &found, reserved)?;
        if let Some(room) = hook.room.as_deref() {
            turns(
                hook,
                room,
                &page.ok_or(REFUSED)?,
                &terms,
                &mut pool,
                batched,
            )?;
        }
        let blend = *BLEND.get().ok_or("ranking unavailable")?;
        let rows: Vec<_> = pool
            .values()
            .map(|hit| Evidence {
                raw: hit.reference.raw,
                at: hit.reference.at,
                turn: hit.reference.kind == "turn",
            })
            .collect();
        let query = query.to_owned();
        let profile = self.profile.clone();
        let now = seconds_of(SystemTime::now());
        let (send, recv) = mpsc::channel();
        if Instant::now() >= until {
            return Err(TIMEOUT);
        }
        std::thread::Builder::new()
            .spawn(move || {
                let _ = send.send(blend(&query, &rows, &profile, now));
            })
            .map_err(|_| "ranking unavailable")?;
        let answer = recv
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => TIMEOUT,
                mpsc::RecvTimeoutError::Disconnected => "ranking failed",
            })??;
        let Some(scores) = answer else {
            return Ok(Vec::new());
        };
        if scores.len() != pool.len() || scores.iter().any(|b| !b.is_finite() || *b <= 0.) {
            return Err(MALFORMED);
        }
        let mut ranked = Vec::new();
        for (mut hit, b) in pool.into_values().zip(scores) {
            let r = &mut hit.reference;
            r.blend = f64::from(b);
            r.score_milli = score_milli(r.raw, r.blend);
            if u64::from(r.score_milli) > self.bar {
                ranked.push(hit);
            }
        }
        ranked.sort_by(|a, b| {
            let (a, b) = (&a.reference, &b.reference);
            b.score_milli
                .cmp(&a.score_milli)
                .then(b.at.cmp(&a.at))
                .then(a.kind.cmp(&b.kind))
                .then(a.id.cmp(&b.id))
        });
        Ok(ranked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_search_keeps_the_words_and_a_bounded_count_even_at_saturation(
            chars in prop::collection::vec(any::<char>(), 0..40),
            count in any::<usize>(),
        ) {
            let words: String = chars.into_iter().collect();
            let extra = 1 + NEWEST_KINDS.len();
            let edge = (usize::MAX - extra) / 2;
            for n in [0, count, edge, edge + 1, usize::MAX] {
                let args: Value = serde_json::from_str(&find_args(&words, n)).unwrap();
                let wide = 2 * n as u128 + extra as u128;
                let expected = usize::try_from(wide).unwrap_or(usize::MAX);
                let wanted = json!({"words": words, "kind": null, "count": expected});
                prop_assert_eq!(args, wanted);
            }
        }
    }

    #[test]
    fn only_a_positive_integer_setting_replaces_the_default_deadline() {
        assert_eq!(deadline_ms(None), DEFAULT_MS);
        for bad in [json!(0), json!(-1), json!(1.5), json!("1"), Value::Null] {
            let setting = json!({"value": {"Int": bad}});
            assert_eq!(deadline_ms(Some(&setting)), DEFAULT_MS, "{setting}");
        }
        for ms in [1, DEFAULT_MS + 1, i64::MAX as u64] {
            assert_eq!(deadline_ms(Some(&json!({"value": {"Int": ms}}))), ms);
        }
    }

    #[test]
    fn the_threshold_a_person_set_reaches_the_judgment_while_the_judge_pack_is_active() {
        let asked = (ASK_UP, "setting.read", json!(ASK_UP).to_string());
        assert!(calls().any(|call| call == asked));
        let answered = |state: &str| {
            let packs = json!([{"name": "judge", "state": state}]);
            BTreeMap::from([
                (
                    "pack.list_catalogue",
                    Ok(json!({"output": {"packs": packs}})),
                ),
                (ASK_UP, Ok(json!({"output": {"value": {"Int": 700}}}))),
            ])
        };
        assert_eq!(ask_up(&answered("Active")), Some(json!({"Int": 700})));
        assert_eq!(ask_up(&answered("Halted")), None);
    }

    #[test]
    fn a_start_is_judged_by_the_fit_and_the_fewest_labels_of_its_view() {
        let switch = json!({"output": {"mark": "Risky", "value": {"Text": "trial"}}});
        let answers = BTreeMap::from([(JUDGE, Ok(switch))]);
        let fit = json!({"Map": {"a scope's pin": {"Text": "the map fitted to it"}}});
        let judged = |labels_min| {
            let values = start_blocks::Values {
                fit: from_value(fit.clone()).unwrap(),
                labels_min,
                ..start_blocks::Values::shipped()
            };
            judging(&answers, &values).map(|by| (by.mode, by.fit, by.minimum))
        };
        assert_eq!(judged(7), Some(("trial", fit["Map"].clone(), 7)));
        assert!(judged(0).is_none());
    }

    // Guards against a start paying for model calls nobody with owner authority approved.
    #[test]
    fn a_judge_setting_without_the_risky_mark_installs_no_judging() {
        let fit = json!({"value": {"Map": {"a scope's pin": {"Text": "the map fitted to it"}}}});
        let labels = json!({"value": {"Int": 7}});
        let unmarked = json!({"mark": "Ordinary", "value": {"Text": "trial"}});
        assert!(Settings::read(&unmarked, &fit, &labels).is_none());
        let absent = json!({"value": {"Text": "trial"}});
        assert!(Settings::read(&absent, &fit, &labels).is_none());
        let marked = json!({"mark": "Risky", "value": {"Text": "trial"}});
        assert_eq!(
            Settings::read(&marked, &fit, &labels).map(|read| read.mode),
            Some("trial")
        );
    }
}
