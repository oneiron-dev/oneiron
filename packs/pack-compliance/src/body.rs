//! The body: one entry per verb and the hook. It writes nothing itself: it answers a batch the Gate applies whole.

use crate::direction::{classify, with_change};
use crate::forms::{
    BasisArgs, ChangeClass, Changed, Claimed, Coverage, GovernedValue, JudgeArgs, MarkArgs, PlaceArgs, RuleRow, Rules, RulesChange, RulesReadArgs, UnmarkArgs, Verdict, Verdicts, VerifyArgs,
    Verified, rule_row_id,
};
use crate::judge::{Dials, MOST_RECEIVERS, Send, is_stale, judge, normalize_place, normalize_token, place_chain};
use crate::{HOOK_BEFORE_SEND, keys, kinds, seed, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewClaim, Source, Stake, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// The most rows one change, verification or evidence list takes: a ceiling that keeps the process alive.
pub const MOST_ROWS: usize = 10_000;

/// The compiled body of the compliance pack. It keeps no state.
pub struct ComplianceBody;

impl CompiledBody for ComplianceBody {
    fn pin(&self) -> Pin {
        crate::declaration().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = crate::declaration();
        let verb = decl.verbs.iter().find(|v| &v.name == name).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("no entry {name}")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let dials = dials(cx);
        if name == &verbs::JUDGE {
            let a: JudgeArgs = decode(&args)?;
            if a.receivers.len() > MOST_RECEIVERS {
                return Err(refuse(words::TOO_MANY, format!("more than {MOST_RECEIVERS} receivers in one call")));
            }
            let rows = in_force(view, cx)?.rules();
            let now_secs = cx.at.0 / 1000;
            let verdicts = a.receivers.iter().map(|receiver| judge(&rows, &dials, &Send { channel: &a.channel, sender: &a.sender, receiver, now_secs })).collect();
            answer(&Verdicts { verdicts }, Batch::new())
        } else if name == &verbs::RULES_READ {
            let a: RulesReadArgs = decode(&args)?;
            let chain = a.place.as_deref().map(|place| place_chain(&normalize_place(place)));
            let channel = a.channel.as_deref().map(normalize_token);
            let rows = in_force(view, cx)?.rules().into_iter().filter(|row| chain.as_ref().is_none_or(|chain| chain.contains(&row.place)));
            let rows = rows.filter(|row| channel.as_ref().is_none_or(|c| row.channel == crate::forms::CHANNEL_ANY || &row.channel == c)).collect();
            answer(&Rules { rows }, Batch::new())
        } else if name == &verbs::COVERAGE {
            let rows = in_force(view, cx)?.rules();
            let places: BTreeSet<String> = rows.iter().filter(|r| r.place != crate::forms::PLACE_NONE).map(|r| r.place.clone()).collect();
            let channels: BTreeSet<String> = rows.iter().filter(|r| r.channel != crate::forms::CHANNEL_ANY).map(|r| r.channel.clone()).collect();
            let stale = rows.iter().filter(|r| is_stale(r, cx.at.0 / 1000, dials.verified_max_age_secs)).map(RuleRow::rule_ref).collect();
            let coverage = Coverage { places: places.into_iter().collect(), channels: channels.into_iter().collect(), strict_place: dials.strict_place, stale, warning: seed::warning() };
            answer(&coverage, Batch::new())
        } else if name == &verbs::RULES_TIGHTEN || name == &verbs::RULES_LOOSEN {
            change(name, cx, view, &dials, decode(&args)?)
        } else if name == &verbs::RULES_VERIFY {
            verify(cx, view, &dials, decode(&args)?)
        } else {
            claim(name, cx, view, core, &decl, &args)
        }
    }

    /// Before a send: today it cannot tell who is governed (see `receivers_governed`), so it goes on.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_BEFORE_SEND {
            return Err(refuse(words::NO_SUCH_ENTRY, format!("no hook {hook}")));
        }
        // A send whose frame does not read cannot be judged: it asks and never passes in silence (COMP-I3).
        let Ok(frame) = postcard::from_bytes::<ActInput>(&point.args) else {
            return Ok(vec![HookOutcome::Ask { question: format!("compliance cannot read the receivers of {}; send it anyway?", point.verb) }]);
        };
        Ok(before_send(&receivers_governed(&frame)))
    }
}

/// Which receivers of a send a pack marked as worked, with the verdict each must pass.
// CHOICE[COMP-1]: who is bound is a receiver that a pack marked as worked; routine booking and support mail are not.
// NEED G79, G87, LEAD-CLAIM-READ: the hook is handed addresses, not the persons the Gate resolved (G79); no contact
// of the core ties an address to a person (G87); and a claim read back does not decode in a body (LEAD-CLAIM-READ).
// So no receiver is known to be governed yet, and the hook goes on. Sentences 2, 4, 5 and 8b are NOT PASSED.
fn receivers_governed(_frame: &ActInput) -> Vec<Verdict> {
    Vec::new()
}

/// The hook's outcomes for the verdicts of the governed receivers: on with no note when every one passes (none
/// governed: at once); else one ask that names each row that failed.
pub fn before_send(governed: &[Verdict]) -> Vec<HookOutcome> {
    let failed: Vec<String> = governed
        .iter()
        .flat_map(|v| v.asks.iter().map(move |f| (v, f)))
        .map(|(v, f)| match &f.rule {
            Some(r) => format!("{:?} ({} {} {}; judged at {})", f.reason, r.place, r.channel, r.kind.as_str(), v.place_judged),
            None => format!("{:?} (judged at {})", f.reason, v.place_judged),
        })
        .collect();
    if failed.is_empty() {
        return vec![HookOutcome::Continue];
    }
    vec![HookOutcome::Ask { question: format!("compliance asks before this send: {}", failed.join("; ")) }]
}

/// The rows in force at the act's place: every stored row at the place or a wider one; while none is stored,
/// the shipped seed (the old rule: "the seed is the active pack only while the vault holds none").
struct InForce {
    stored: Vec<(RowKey, core_pack_api::rows::store::Row, RuleRow)>,
    seed: Vec<RuleRow>,
}

impl InForce {
    fn rules(&self) -> Vec<RuleRow> {
        if self.stored.is_empty() { self.seed.clone() } else { self.stored.iter().map(|(_, _, rule)| rule.clone()).collect() }
    }
}

fn in_force(view: &dyn View, cx: &ActContext) -> Result<InForce, Refusal> {
    let mut stored = Vec::new();
    for (key, row) in view.scan(&kinds::TABLE_RULE, &[]) {
        if row.kind != kinds::RULE || !cx.place.is_inside(&row.place) {
            continue;
        }
        // A stored row that does not read fails closed: nothing is judged on a guess.
        let rule: RuleRow = row.read_in_form().map_err(|_| refuse(words::ROWS_INVALID, "a stored rule row does not read".to_string()))?;
        stored.push((RowKey::new(kinds::TABLE_RULE, key), row, rule));
    }
    let seed = if stored.is_empty() { seed::seed_rows().map_err(|why| refuse(words::ROWS_INVALID, why))? } else { Vec::new() };
    Ok(InForce { stored, seed })
}

/// Puts rows at the act's place, expecting every stored row in force as it was read: a row changed in between
/// makes the batch stale, and the Gate refuses it. While the seed is in force, the whole of it is put with them.
fn put_rows(cx: &ActContext, held: &InForce, next: &[RuleRow], changed: &[RuleRow]) -> Result<(Batch, u32), Refusal> {
    let mut batch = Batch::new();
    for (key, row, _) in &held.stored {
        batch = batch.expect(key.clone(), Expected::Version(row.version()));
    }
    let to_put = if held.stored.is_empty() { next } else { changed };
    for rule in to_put {
        let rule_ref = rule.rule_ref();
        if held.stored.iter().any(|(_, row, held)| held.rule_ref() == rule_ref && row.place != cx.place) {
            return Err(refuse(words::ROWS_INVALID, format!("the row {} {} {} stands at a wider place: change it there", rule.place, rule.channel, rule.kind.as_str())));
        }
        let key = RowKey::by_id(kinds::TABLE_RULE, rule_row_id(&cx.place, &rule_ref));
        if !held.stored.iter().any(|(k, _, _)| k == &key) {
            batch = batch.expect(key.clone(), Expected::Absent);
        }
        let draft = Draft::in_form(key, kinds::RULE, cx.place, rule).map_err(|_| refuse(words::ROWS_INVALID, "a rule row does not encode".to_string()))?;
        batch = batch.put(draft);
    }
    Ok((batch, to_put.len() as u32))
}

fn change(name: &Name, cx: &ActContext, view: &dyn View, dials: &Dials, change: RulesChange) -> Result<Answer, Refusal> {
    if change.rows.is_empty() || change.rows.len() > MOST_ROWS {
        return Err(refuse(words::TOO_MANY, format!("a change names between 1 and {MOST_ROWS} rows")));
    }
    let held = in_force(view, cx)?;
    let current = held.rules();
    let next = with_change(&current, &change.rows);
    if next.len() != current.len() + change.rows.iter().filter(|r| !current.iter().any(|c| c.rule_ref() == r.rule_ref())).count()
        || change.rows.iter().map(RuleRow::rule_ref).collect::<BTreeSet<_>>().len() != change.rows.len()
    {
        return Err(refuse(words::ROWS_INVALID, "a change names one place, channel and kind twice".to_string()));
    }
    seed::validate(&next, &dials.strict_place).map_err(|why| refuse(words::ROWS_INVALID, why))?;
    let class = classify(&current, &next);
    // COMP-I2: only a tightening or a refresh lands at once; a looser row waits for an Owner through `loosen`.
    if name == &verbs::RULES_TIGHTEN && class == ChangeClass::LooseningOrUnordered {
        return Err(refuse(words::NOT_TIGHTER, "this change lets a send through that the rows in force ask for, or cannot be ordered; compliance.rules.loosen takes it, with an Owner's yes".to_string()));
    }
    let (batch, rows_put) = put_rows(cx, &held, &next, &change.rows)?;
    answer(&Changed { class, rows_put }, batch)
}

fn verify(cx: &ActContext, view: &dyn View, dials: &Dials, args: VerifyArgs) -> Result<Answer, Refusal> {
    if args.rows.is_empty() || args.rows.len() > MOST_ROWS {
        return Err(refuse(words::TOO_MANY, format!("a verification names between 1 and {MOST_ROWS} rows")));
    }
    let held = in_force(view, cx)?;
    let current = held.rules();
    let now_secs = cx.at.0 / 1000;
    let mut seen = BTreeSet::new();
    let mut changed = Vec::new();
    for checked in &args.rows {
        if checked.verified_at == 0 || checked.verified_at > now_secs {
            return Err(refuse(words::VERIFIED_IN_FUTURE, "verified_at is a nonzero past or present Unix second".to_string()));
        }
        if !seen.insert(checked.rule.clone()) {
            return Err(refuse(words::ROWS_INVALID, "a verification names one row twice".to_string()));
        }
        let mut row = current.iter().find(|r| r.rule_ref() == checked.rule).cloned().ok_or_else(|| refuse(words::NO_SUCH_RULE, format!("no row {} {} {} here", checked.rule.place, checked.rule.channel, checked.rule.kind.as_str())))?;
        if row.version != checked.expected_version {
            return Err(refuse(words::ROWS_INVALID, "expected_version does not match the row in force".to_string()));
        }
        row.source = checked.source.clone();
        row.verified_at = checked.verified_at;
        changed.push(row);
    }
    let next = with_change(&current, &changed);
    seed::validate(&next, &dials.strict_place).map_err(|why| refuse(words::ROWS_INVALID, why))?;
    let (batch, _) = put_rows(cx, &held, &next, &changed)?;
    answer(&Verified { rows_verified: changed.len() as u32 }, batch)
}

/// The four claim verbs: each states one claim on the person's entity, at the act's place.
fn claim(name: &Name, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, decl: &core_pack_api::Declaration, args: &[u8]) -> Result<Answer, Refusal> {
    if name == &verbs::GOVERNED_UNMARK {
        return unmark(cx, core, decode(args)?);
    }
    let (kind, subject, value, source, written_from) = if name == &verbs::GOVERNED_MARK {
        let a: MarkArgs = decode(args)?;
        let value = GovernedValue { worked_by: a.worked_by };
        (kinds::GOVERNED, a.subject, json(&value), Source::UserStated, Vec::new())
    } else if name == &verbs::BASIS_PUT {
        let a: BasisArgs = decode(args)?;
        if a.evidence.len() > MOST_ROWS {
            return Err(refuse(words::TOO_MANY, format!("more than {MOST_ROWS} evidence rows")));
        }
        (kinds::BASIS, a.subject, json(&a.basis), Source::UserStated, a.evidence)
    } else if name == &verbs::PLACE_OBSERVE {
        let a: PlaceArgs = decode(args)?;
        (kinds::PLACE, a.subject, json(&a.observed), Source::Observed, Vec::new())
    } else {
        return Err(refuse(words::NO_SUCH_ENTRY, format!("no entry {name}")));
    };
    let kind_decl = decl.kinds.iter().find(|k| k.name == kind).expect("a kind this pack declares");
    let new = NewClaim {
        subject: EntityId(subject.0),
        predicate: kind,
        value,
        holds: Window { from: Some(cx.at), until: None },
        place: cx.place,
        source,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from,
        origin: cx.act.to_stored().to_vec(),
    };
    let class = match cx.actor.kind {
        HolderKind::Person => WriterClass::Human,
        HolderKind::Machine | HolderKind::Pack => WriterClass::Agent,
    };
    let (claim, batch) = core.memory().state_claim(view, kind_decl, &WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at }, new)?;
    answer(&Claimed { claim }, batch)
}

/// Memory's own verb that closes a claim (`core-gate-bodies`, `memory.withdraw_claim`).
const WITHDRAW_CLAIM: Name = Name::new("memory.withdraw_claim");

/// Withdraws the claim `mark` stated, by Memory's own verb at the act's place: held, the act waits on it.
fn unmark(cx: &ActContext, core: &dyn CoreCalls, a: UnmarkArgs) -> Result<Answer, Refusal> {
    // The verb's input is Memory's claim reference, the subject and then the claim's id; its form is not in
    // `core-pack-api`, so the pair is written in that order (a line for the lead).
    let args = postcard::to_allocvec(&(a.subject, a.claim)).expect("two ids encode");
    match core.call_verb(&WITHDRAW_CLAIM, &ActInput { place: Some(cx.place), args, ..ActInput::default() }.encode()) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => answer(&Claimed { claim: a.claim }, Batch::new()),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// The Setting values a verdict reads, from the values in force for the act (defaults when absent).
fn dials(cx: &ActContext) -> Dials {
    use crate::declaration::{PLACE_FLOOR_DEFAULT, STRICT_PLACE_DEFAULT, VERIFIED_MAX_AGE_SECS_DEFAULT};
    let int = |key: &Name, default: i64| match cx.settings.get(key) {
        Some(Value::Int(n)) => *n,
        _ => default,
    };
    Dials {
        strict_place: match cx.settings.get(&keys::STRICT_PLACE) {
            Some(Value::Text(t)) => t.clone(),
            _ => STRICT_PLACE_DEFAULT.into(),
        },
        place_floor: int(&keys::PLACE_FLOOR, PLACE_FLOOR_DEFAULT),
        verified_max_age_secs: int(&keys::VERIFIED_MAX_AGE_SECS, VERIFIED_MAX_AGE_SECS_DEFAULT).max(0) as u64,
        // An unreadable value reads as off: a governed send then asks for a recorded opt-in (the old rule).
        contact_without_recorded_objection: matches!(cx.settings.get(&keys::CONTACT_WITHOUT_RECORDED_OBJECTION), Some(Value::Bool(true)) | None),
    }
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("a claim's value is plain data")
}

fn decode<T: DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| refuse(words::INPUT_UNREADABLE, "the arguments do not read as the verb's input form".to_string()))
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

fn refuse(word: Name, why: String) -> Refusal {
    Refusal::new(word, why)
}
