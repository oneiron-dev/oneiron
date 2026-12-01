//! The body: one entry per verb and the hook. It writes nothing itself: it answers a batch the Gate applies whole.

use crate::declaration::WITHDRAW_CLAIM;
use crate::direction::{classify, replaces, with_change};
use crate::forms::{
    BasisArgs, BasisValue, ChangeClass, Changed, Claimed, Coverage, FIELD_RULE, GovernedValue, JudgeArgs, MarkArgs, PlaceArgs, RuleInForce, RuleRef, RuleRow, Rules, RulesChange, RulesReadArgs, UnmarkArgs, Verdict,
    Verdicts, VerifyArgs, Verified, rule_row_id,
};
use crate::judge::{ByPlace, Dials, MOST_RECEIVERS, Send, is_stale, judge_at, normalize_place, normalize_token, place_chain};
use crate::{HOOK_BEFORE_SEND, keys, kinds, seed, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    BeliefState, ClaimBody, ClaimId, EntityId, NewClaim, NewRecord, RecordBody, Source, Stake, TABLE_CLAIM, WriteContext, Writer, WriterClass, claim_of_key, record_key,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The most rows one change, verification or evidence list takes: a ceiling that keeps the process alive.
pub const MOST_ROWS: usize = 10_000;

/// The compiled body of the compliance pack. It keeps no state.
pub struct ComplianceBody;

impl CompiledBody for ComplianceBody {
    fn pin(&self) -> Pin {
        crate::declaration().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let declared = crate::declaration::declared_verbs();
        let verb = declared.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("no entry {name}")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let dials = dials(cx);
        if name == &verbs::JUDGE {
            let a: JudgeArgs = decode(&args)?;
            if a.receivers.len() > MOST_RECEIVERS {
                return Err(Refusal::new(words::TOO_MANY, format!("more than {MOST_RECEIVERS} receivers in one call")));
            }
            let rows = in_force(view, cx, core, None)?.rules();
            let now_secs = cx.at.0 / 1000;
            // The rows are grouped by place once; each receiver looks its rows up.
            let at = ByPlace::of(&rows);
            let verdicts = a.receivers.iter().map(|receiver| judge_at(&at, &dials, &Send { channel: &a.channel, sender: &a.sender, receiver, now_secs })).collect();
            answer(&Verdicts { verdicts }, Batch::new())
        } else if name == &verbs::RULES_READ {
            let a: RulesReadArgs = decode(&args)?;
            let chain = a.place.as_deref().map(|place| place_chain(&normalize_place(place)));
            let channel = a.channel.as_deref().map(normalize_token);
            let rows = in_force(view, cx, core, None)?.rules().into_iter().filter(|row| chain.as_ref().is_none_or(|chain| chain.contains(&row.place)));
            let rows = rows.filter(|row| channel.as_ref().is_none_or(|c| row.channel == crate::forms::CHANNEL_ANY || &row.channel == c)).collect();
            answer(&Rules { rows }, Batch::new())
        } else if name == &verbs::COVERAGE {
            let shipped = seed::shipped().map_err(|why| Refusal::new(words::ROWS_INVALID, why))?;
            let rows = in_force(view, cx, core, Some(shipped.rows))?.rules();
            let places: BTreeSet<String> = rows.iter().filter(|r| r.place != crate::forms::PLACE_NONE).map(|r| r.place.clone()).collect();
            let channels: BTreeSet<String> = rows.iter().filter(|r| r.channel != crate::forms::CHANNEL_ANY).map(|r| r.channel.clone()).collect();
            let stale = rows.iter().filter(|r| is_stale(r, cx.at.0 / 1000, dials.verified_max_age_secs)).map(RuleRow::rule_ref).collect();
            let coverage = Coverage { places: places.into_iter().collect(), channels: channels.into_iter().collect(), strict_place: dials.strict_place, stale, warning: shipped.warning };
            answer(&coverage, Batch::new())
        } else if name == &verbs::RULES_TIGHTEN || name == &verbs::RULES_LOOSEN {
            change(name, cx, view, core, &dials, decode(&args)?)
        } else if name == &verbs::RULES_VERIFY {
            verify(cx, view, core, &dials, decode(&args)?)
        } else {
            claim(name, cx, view, core, &args)
        }
    }

    /// Before a send: today no receiver can be tied to a person (see `receivers_governed`), so it goes on.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_BEFORE_SEND {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no hook {hook}")));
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
// NEED G79, G87: the hook is handed addresses, not the persons the Gate resolved (G79), and no contact of the core
// ties an address to a person (G87). A body decodes the claims it reads now (`standing_claims`), but no receiver of
// a send can be tied to the person a claim is about: no receiver is known to be governed, and the hook goes on.
// Sentences 2, 5 and the hook's half of 4 are NOT PASSED.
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

/// The rows in force at the act's place: of every identity (place of law, channel, kind) the ONE rule whose row
/// of `compliance.rule_in_force` sits at the act's place or the nearest wider one, read from the record that row
/// names; while none is stored there, the shipped seed (the old rule: "the seed is the active pack only while the
/// vault holds none").
struct InForce {
    stored: BTreeMap<RuleRef, (RowKey, Row, RuleInForce, RuleRow)>,
    seed: Vec<RuleRow>,
}

impl InForce {
    fn rules(&self) -> Vec<RuleRow> {
        if self.stored.is_empty() { self.seed.clone() } else { self.stored.values().map(|(_, _, _, rule)| rule.clone()).collect() }
    }
}

/// `shipped`: the seed's rows when the caller has read the seed already in this call.
fn in_force(view: &dyn View, cx: &ActContext, core: &dyn CoreCalls, shipped: Option<Vec<RuleRow>>) -> Result<InForce, Refusal> {
    let mut stored: BTreeMap<RuleRef, (RowKey, Row, RuleInForce, RuleRow)> = BTreeMap::new();
    for (key, row) in view.scan(&kinds::TABLE_RULE_IN_FORCE, &[]) {
        if row.kind != kinds::RULE_IN_FORCE || !cx.place.is_inside(&row.place) {
            continue;
        }
        // A stored row that does not read fails closed: nothing is judged on a guess.
        let names: RuleInForce = row.read_in_form().map_err(|_| Refusal::new(words::ROWS_INVALID, "a stored row of the rules in force does not read".to_string()))?;
        // A record that is gone (erased, deleted) took its rule with it: the row that named it names nothing.
        let Some(record) = core.memory().read_row(view, &record_key(names.record)).and_then(|record| record.read::<RecordBody>()) else { continue };
        let rule: RuleRow = record.fields.get(FIELD_RULE).and_then(|json| serde_json::from_str(json).ok()).ok_or_else(|| Refusal::new(words::ROWS_INVALID, "a rule's record does not read".to_string()))?;
        // Two rows of one identity: the one at the nearer place is in force here.
        if stored.get(&names.rule).is_none_or(|(_, held, _, _)| row.place.is_inside(&held.place)) {
            stored.insert(names.rule.clone(), (RowKey::new(kinds::TABLE_RULE_IN_FORCE, key), row, names, rule));
        }
    }
    let seed = match shipped {
        _ if !stored.is_empty() => Vec::new(),
        Some(rows) => rows,
        None => seed::seed_rows().map_err(|why| Refusal::new(words::ROWS_INVALID, why))?,
    };
    Ok(InForce { stored, seed })
}

/// Puts rules at the act's place: for each a new record of its words, which names the record it replaces as its
/// source, and the row that says this record is in force. Every row in force is expected as it was read: a
/// change made in between makes the batch stale, and the Gate refuses it. A rule whose identity stands at a
/// wider place is put at the act's place and is the one in force here from then on.
fn put_rows(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, held: &InForce, rows: &[&RuleRow]) -> Result<Batch, Refusal> {
    let declared = crate::declaration::declared_kinds();
    let record_kind = declared.iter().find(|k| k.name == kinds::RULE).expect("a kind this pack declares");
    let place_bytes = postcard::to_allocvec(&cx.place).expect("a place is plain data");
    let mut batch = Batch::new();
    let mut expected = BTreeSet::new();
    for (key, row, _, _) in held.stored.values() {
        batch = batch.expect(key.clone(), Expected::Version(row.version()));
        expected.insert(key.clone());
    }
    for rule in rows {
        let rule_ref = rule.rule_ref();
        let replaced = held.stored.get(&rule_ref).map(|(_, _, names, _)| names.record);
        let whole = json(*rule);
        // What makes this record one of its own, and never its words: where it is put, the rule's identity and
        // version, and the record it replaces.
        let replaces = replaced.map(|old| old.0.to_stored().to_vec()).unwrap_or_default();
        let origin = [&place_bytes[..], rule.place.as_bytes(), b"|", rule.channel.as_bytes(), b"|", rule.kind.as_str().as_bytes(), &rule.version.to_be_bytes(), &replaces].concat();
        let new = NewRecord {
            place: cx.place,
            text: format!("{}\n{}\n{}", rule.requirement, rule.penalty_note, rule.source.citation),
            fields: [(FIELD_RULE.to_string(), whole)].into_iter().collect(),
            source: Source::Imported,
            level: level::PRIVATE,
            written_from: replaced.map(record_key).into_iter().collect(),
            origin,
        };
        let (record, put) = core.memory().put_record(view, record_kind, &writer(cx), new)?;
        batch = batch.and(put);
        let key = RowKey::by_id(kinds::TABLE_RULE_IN_FORCE, rule_row_id(&cx.place, &rule_ref));
        if expected.insert(key.clone()) {
            batch = batch.expect(key.clone(), view.get(&key).map_or(Expected::Absent, |stands| Expected::Version(stands.version())));
        }
        let names = RuleInForce { rule: rule_ref, version: rule.version, record };
        let draft = Draft::in_form(key, kinds::RULE_IN_FORCE, cx.place, &names).map_err(|_| Refusal::new(words::ROWS_INVALID, "a row of the rules in force does not encode".to_string()))?;
        batch = batch.put(draft);
    }
    Ok(batch)
}

/// Who writes in this act, as Memory records it.
fn writer(cx: &ActContext) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person => WriterClass::Human,
        HolderKind::Machine | HolderKind::Pack => WriterClass::Agent,
    };
    WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at }
}

fn change(name: &Name, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, dials: &Dials, change: RulesChange) -> Result<Answer, Refusal> {
    if change.rows.is_empty() || change.rows.len() > MOST_ROWS {
        return Err(Refusal::new(words::TOO_MANY, format!("a change names between 1 and {MOST_ROWS} rows")));
    }
    let held = in_force(view, cx, core, None)?;
    let current = held.rules();
    let by_ref: BTreeMap<RuleRef, &RuleRow> = current.iter().map(|row| (row.rule_ref(), row)).collect();
    if change.rows.iter().map(RuleRow::rule_ref).collect::<BTreeSet<_>>().len() != change.rows.len() {
        return Err(Refusal::new(words::ROWS_INVALID, "a change names one place, channel and kind twice".to_string()));
    }
    let next = with_change(&current, &change.rows);
    seed::validate(&next, &dials.strict_place).map_err(|why| Refusal::new(words::ROWS_INVALID, why))?;
    let class = classify(&current, &next);
    // COMP-I2: only a tightening or a refresh lands at once; a looser row waits for an Owner through `loosen`.
    if name == &verbs::RULES_TIGHTEN && class == ChangeClass::LooseningOrUnordered {
        return Err(Refusal::new(words::NOT_TIGHTER, "this change lets a send through that the rows in force ask for, or cannot be ordered; compliance.rules.loosen takes it, with an Owner's yes".to_string()));
    }
    // Each row against the row in force of its identity: as it stands (nothing to write), a replacement (the next
    // version, the verification kept), or new (its verification not after the act's moment).
    let mut moved = Vec::new();
    for row in &change.rows {
        match by_ref.get(&row.rule_ref()) {
            Some(stands) if *stands == row => continue,
            Some(stands) => replaces(stands, row).map_err(|why| Refusal::new(words::ROWS_INVALID, why))?,
            None if row.verified_at > cx.at.0 / 1000 => return Err(Refusal::new(words::VERIFIED_IN_FUTURE, "verified_at is a nonzero past or present Unix second".to_string())),
            None => {}
        }
        moved.push(row);
    }
    // While the seed is in force nothing is stored: the whole of it is put with the change.
    let to_put: Vec<&RuleRow> = if held.stored.is_empty() { next.iter().collect() } else { moved };
    answer(&Changed { class, rows_put: to_put.len() as u32 }, put_rows(cx, view, core, &held, &to_put)?)
}

fn verify(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, dials: &Dials, args: VerifyArgs) -> Result<Answer, Refusal> {
    if args.rows.is_empty() || args.rows.len() > MOST_ROWS {
        return Err(Refusal::new(words::TOO_MANY, format!("a verification names between 1 and {MOST_ROWS} rows")));
    }
    let held = in_force(view, cx, core, None)?;
    let current = held.rules();
    let by_ref: BTreeMap<RuleRef, &RuleRow> = current.iter().map(|row| (row.rule_ref(), row)).collect();
    let now_secs = cx.at.0 / 1000;
    let mut seen = BTreeSet::new();
    let mut changed = Vec::new();
    for checked in &args.rows {
        if checked.verified_at == 0 || checked.verified_at > now_secs {
            return Err(Refusal::new(words::VERIFIED_IN_FUTURE, "verified_at is a nonzero past or present Unix second".to_string()));
        }
        if !seen.insert(&checked.rule) {
            return Err(Refusal::new(words::ROWS_INVALID, "a verification names one row twice".to_string()));
        }
        let mut row = by_ref.get(&checked.rule).map(|row| (*row).clone()).ok_or_else(|| Refusal::new(words::NO_SUCH_RULE, format!("no row {} {} {} here", checked.rule.place, checked.rule.channel, checked.rule.kind.as_str())))?;
        if row.version != checked.expected_version {
            return Err(Refusal::new(words::ROWS_INVALID, "expected_version does not match the row in force".to_string()));
        }
        row.source = checked.source.clone();
        row.verified_at = checked.verified_at;
        changed.push(row);
    }
    let next = with_change(&current, &changed);
    seed::validate(&next, &dials.strict_place).map_err(|why| Refusal::new(words::ROWS_INVALID, why))?;
    let to_put: Vec<&RuleRow> = if held.stored.is_empty() { next.iter().collect() } else { changed.iter().collect() };
    answer(&Verified { rows_verified: changed.len() as u32 }, put_rows(cx, view, core, &held, &to_put)?)
}

/// The four claim verbs. `mark`, `basis.put` and `place.observe` state one claim on the person's entity, at the
/// act's place; `unmark` withdraws the governed claim.
fn claim(name: &Name, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &[u8]) -> Result<Answer, Refusal> {
    if name == &verbs::GOVERNED_UNMARK {
        return unmark(cx, view, core, decode(args)?);
    }
    // A person's own statement, or what a machine or a pack reasoned from the rows it holds.
    let stated = match cx.actor.kind {
        HolderKind::Person => Source::UserStated,
        HolderKind::Machine | HolderKind::Pack => Source::Inferred,
    };
    // `one_per`: the part of the value that, with the subject and the kind, names the ONE standing claim.
    let (kind, subject, value, one_per, source, written_from) = if name == &verbs::GOVERNED_MARK {
        let a: MarkArgs = decode(args)?;
        (kinds::GOVERNED, a.subject, json(&GovernedValue { worked_by: a.worked_by }), Some(None), stated, Vec::new())
    } else if name == &verbs::BASIS_PUT {
        let a: BasisArgs = decode(args)?;
        if a.evidence.len() > MOST_ROWS {
            return Err(Refusal::new(words::TOO_MANY, format!("more than {MOST_ROWS} evidence rows")));
        }
        (kinds::BASIS, a.subject, json(&a.basis), Some(Some(normalize_token(&a.basis.channel))), stated, a.evidence)
    } else if name == &verbs::PLACE_OBSERVE {
        let a: PlaceArgs = decode(args)?;
        (kinds::PLACE, a.subject, json(&a.observed), None, Source::Observed, Vec::new())
    } else {
        return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no entry {name}")));
    };
    // One standing claim per person and kind (a basis: per channel too). The same value again writes nothing; a
    // changed one withdraws the standing claim, and the new one is stated in the same act.
    if let Some(channel) = one_per {
        for (standing, body) in standing_claims(view, cx, subject, &kind) {
            let same_lane = channel.as_ref().is_none_or(|c| serde_json::from_str::<BasisValue>(&body.value).is_ok_and(|v| &normalize_token(&v.channel) == c));
            if same_lane && body.value == value {
                return answer(&Claimed { claim: standing }, Batch::new());
            }
            if same_lane && let Some(waits) = withdraw(cx, core, subject, standing)? {
                return Ok(waits);
            }
        }
    }
    let kinds_declared = crate::declaration::declared_kinds();
    let kind_decl = kinds_declared.iter().find(|k| k.name == kind).expect("a kind this pack declares");
    let new = NewClaim {
        subject,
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
    let (claim, batch) = core.memory().state_claim(view, kind_decl, &writer(cx), new)?;
    answer(&Claimed { claim }, batch)
}

/// The believed claims of `kind` on `subject` that the act's view shows (a claim's key starts with its subject).
fn standing_claims(view: &dyn View, cx: &ActContext, subject: EntityId, kind: &Name) -> Vec<(ClaimId, ClaimBody)> {
    let on_subject = view.scan(&TABLE_CLAIM, &subject.0.to_stored());
    let of_kind = on_subject.into_iter().filter(|(_, row)| &row.kind == kind && cx.place.is_inside(&row.place));
    let read = of_kind.filter_map(|(key, row)| Some((claim_of_key(&RowKey::new(TABLE_CLAIM, key))?.1, row.read::<ClaimBody>()?)));
    read.filter(|(_, body)| body.subject == subject && body.belief == BeliefState::Believed).collect()
}

/// Withdraws one claim by Memory's own verb at the act's place; `Some` when the act waits on a held withdraw.
fn withdraw(cx: &ActContext, core: &dyn CoreCalls, subject: EntityId, claim: ClaimId) -> Result<Option<Answer>, Refusal> {
    // The verb's input is Memory's claim reference, the subject and then the claim's id; its form is not in
    // `core-pack-api`, so the pair is written in that order (COMP-CC1).
    let args = postcard::to_allocvec(&(subject, claim)).expect("two ids encode");
    match core.call_verb(&WITHDRAW_CLAIM, &ActInput { place: Some(cx.place), args, ..ActInput::default() }.encode()) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
        InnerCall::Held(held) => Ok(Some(Answer::waiting_on(held))),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// Withdraws the claim `mark` stated: only a believed claim of kind `compliance.governed` on the person named,
/// read through the act's view. Anything else answers the one word of a claim that is not there.
fn unmark(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: UnmarkArgs) -> Result<Answer, Refusal> {
    if !standing_claims(view, cx, a.subject, &kinds::GOVERNED).iter().any(|(standing, body)| standing == &a.claim && body.predicate == kinds::GOVERNED) {
        return Err(Refusal::new(words::NO_SUCH_CLAIM, "no governed claim of that id stands on that person here".to_string()));
    }
    match withdraw(cx, core, a.subject, a.claim)? {
        Some(waits) => Ok(waits),
        None => answer(&Claimed { claim: a.claim }, Batch::new()),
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
    postcard::from_bytes(args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the arguments do not read as the verb's input form".to_string()))
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}
