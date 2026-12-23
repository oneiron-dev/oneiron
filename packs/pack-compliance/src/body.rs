//! The body: one entry per verb and the hook. It writes nothing itself: it answers a batch the Gate applies whole.

use crate::direction::{classify, replaces, with_change};
use crate::forms::{
    BasisArgs, BasisValue, ChangeClass, Changed, Claimed, Coverage, FIELD_WORDS, GovernedValue, JudgeArgs, MarkArgs, PlaceArgs, RuleInForce, RuleRef, RuleRow, RuleWords, Rules, RulesChange, RulesReadArgs, UnmarkArgs, Verdict,
    Verdicts, VerifyArgs, Verified, rule_row_id,
};
use crate::judge::{ByPlace, Dials, MOST_RECEIVERS, Send, is_stale, judge_at, normalize_place, normalize_token, place_chain};
use crate::{HOOK_BEFORE_SEND, keys, kinds, seed, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    BeliefState, ClaimBody, ClaimId, EntityId, NewClaim, NewRecord, RecordBody, Source, Stake, TABLE_CLAIM, WriteContext, Writer, WriterClass, claim_key, claim_of_key, record_key,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, read_input};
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
            // The judge reads the rows in force alone, never a rule's record.
            let rows = in_force(view, cx, core, None, false)?.binding();
            let now_secs = cx.at.0 / 1000;
            // The rows are grouped by place once; each receiver looks its rows up.
            let at = ByPlace::of(&rows);
            let judged = a.receivers.iter().map(|receiver| judge_at(&at, &dials, &Send { channel: &a.channel, sender: &a.sender, receiver, now_secs }));
            // Two rows of one identity (a narrow place's and a wider one's) both bind; each is named once.
            let verdicts = judged
                .map(|mut verdict| {
                    verdict.bound.dedup();
                    verdict.asks.dedup();
                    verdict
                })
                .collect();
            answer(&Verdicts { verdicts }, Batch::new())
        } else if name == &verbs::RULES_READ {
            let a: RulesReadArgs = decode(&args)?;
            let chain = a.place.as_deref().map(|place| place_chain(&normalize_place(place)));
            let channel = a.channel.as_deref().map(normalize_token);
            let held = in_force(view, cx, core, None, true)?;
            let asked = |place: &String, row_channel: &String| chain.as_ref().is_none_or(|chain| chain.contains(place)) && channel.as_ref().is_none_or(|c| row_channel == crate::forms::CHANNEL_ANY || row_channel == c);
            let rows = held.binding().into_iter().filter(|row| asked(&row.place, &row.channel)).collect();
            let words_not_shown = held.words_not_shown().into_iter().filter(|rule| asked(&rule.place, &rule.channel)).collect();
            answer(&Rules { rows, words_not_shown }, Batch::new())
        } else if name == &verbs::COVERAGE {
            let shipped = seed::shipped().map_err(|why| Refusal::new(words::ROWS_INVALID, why))?;
            let rows = in_force(view, cx, core, Some(shipped.rows), false)?.binding();
            let places: BTreeSet<String> = rows.iter().filter(|r| r.place != crate::forms::PLACE_NONE).map(|r| r.place.clone()).collect();
            let channels: BTreeSet<String> = rows.iter().filter(|r| r.channel != crate::forms::CHANNEL_ANY).map(|r| r.channel.clone()).collect();
            let stale: BTreeSet<RuleRef> = rows.iter().filter(|r| is_stale(r, cx.at.0 / 1000, dials.verified_max_age_secs)).map(RuleRow::rule_ref).collect();
            let coverage = Coverage { places: places.into_iter().collect(), channels: channels.into_iter().collect(), strict_place: dials.strict_place, stale: stale.into_iter().collect(), warning: shipped.warning };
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

/// One stored rule: its row in force, which decides a send, and its words when its record shows.
struct Stored {
    key: RowKey,
    row: Row,
    names: RuleInForce,
    words: Option<RuleWords>,
}

/// The rows in force at the act's place. Strictest wins: of one identity (place of law, channel, kind) the rows
/// at the act's place AND at every wider place bind together, so a row at a narrow place adds strictness there
/// and never hides a wider row. At one place an identity has ONE ROW PER WRITER (the key names the writer the
/// Gate proved): a writer replaces his own row alone, and the rows of the others stand and bind beside it. The shipped seed's row of an identity is in force while no stored row names that
/// identity here (the old rule, "the seed is the active pack only while the vault holds none", kept row by row).
struct InForce {
    /// Of each identity every stored row on the way out from the act's place, the nearest first; of one place the
    /// latest version first.
    stored: BTreeMap<RuleRef, Vec<Stored>>,
    seed: Vec<RuleRow>,
}

impl InForce {
    /// Every row that binds here, in the order of its reference: what the judge reads.
    fn binding(&self) -> Vec<RuleRow> {
        // A row verified again by another writer: the same rule at the same place with a later verification
        // stands beside it, and the later one is read (the older row and its stamp stay as they were).
        let same_rule = |a: &RuleInForce, b: &RuleInForce| RuleInForce { verified_at: b.verified_at, record: b.record, ..a.clone() } == *b;
        let verified_later = |held: &Stored, rows: &[Stored]| rows.iter().any(|other| other.row.place == held.row.place && other.names.verified_at > held.names.verified_at && same_rule(&held.names, &other.names));
        let binds = self.stored.values().flat_map(|rows| rows.iter().filter(move |held| !verified_later(held, rows)));
        let stored = binds.map(|held| held.names.row(held.words.as_ref()));
        let mut rows: Vec<RuleRow> = stored.chain(self.seed.iter().cloned()).collect();
        rows.sort_by_key(RuleRow::rule_ref);
        rows.dedup();
        rows
    }

    /// One row of each identity, the nearest and there the latest version: the row a change or a verification
    /// here is held against.
    fn nearest(&self) -> Vec<RuleRow> {
        let mut rows: Vec<RuleRow> = self.stored.values().filter_map(|rows| rows.first()).map(|held| held.names.row(held.words.as_ref())).chain(self.seed.iter().cloned()).collect();
        rows.sort_by_key(RuleRow::rule_ref);
        rows
    }

    /// The stored row of an identity that a change here is held against, if one is stored.
    fn held(&self, rule: &RuleRef) -> Option<&Stored> {
        self.stored.get(rule).and_then(|rows| rows.first())
    }

    fn words_not_shown(&self) -> Vec<RuleRef> {
        self.stored.iter().filter(|(_, rows)| rows.iter().any(|held| held.words.is_none())).map(|(rule, _)| rule.clone()).collect()
    }
}

/// `shipped`: the seed's rows when the caller has read the seed already in this call. `with_words`: whether the
/// rules' records are read too; the judge never asks for them, so a record that does not show (archived, deleted,
/// erased, withheld) changes no verdict.
fn in_force(view: &dyn View, cx: &ActContext, core: &dyn CoreCalls, shipped: Option<Vec<RuleRow>>, with_words: bool) -> Result<InForce, Refusal> {
    let mut stored: BTreeMap<RuleRef, Vec<Stored>> = BTreeMap::new();
    for (key, row) in view.scan(&kinds::TABLE_RULE_IN_FORCE, &[]) {
        if row.kind != kinds::RULE_IN_FORCE || !cx.place.is_inside(&row.place) {
            continue;
        }
        // A stored row that does not read fails closed: nothing is judged on a guess.
        let names: RuleInForce = row.read_in_form().map_err(|_| Refusal::new(words::ROWS_INVALID, "a stored row of the rules in force does not read".to_string()))?;
        let record = if with_words { core.memory().read_row(view, &record_key(names.record)).and_then(|record| record.read::<RecordBody>()) } else { None };
        let words = record.and_then(|record| record.fields.get(FIELD_WORDS).and_then(|json| serde_json::from_str(json).ok()));
        stored.entry(names.rule.clone()).or_default().push(Stored { key: RowKey::new(kinds::TABLE_RULE_IN_FORCE, key), row, names, words });
    }
    // Every place here holds the act's place, so they lie on one way out: the one inside the other is nearer.
    for rows in stored.values_mut() {
        rows.sort_by(|left, right| match (left.row.place == right.row.place, left.row.place.is_inside(&right.row.place)) {
            (true, _) => right.names.version.cmp(&left.names.version).then_with(|| right.names.verified_at.cmp(&left.names.verified_at)).then_with(|| left.key.cmp(&right.key)),
            (false, true) => std::cmp::Ordering::Less,
            (false, false) => std::cmp::Ordering::Greater,
        });
    }
    let shipped = match shipped {
        Some(rows) => rows,
        None => seed::seed_rows().map_err(|why| Refusal::new(words::ROWS_INVALID, why))?,
    };
    let seed = shipped.into_iter().filter(|row| !stored.contains_key(&row.rule_ref())).collect();
    Ok(InForce { stored, seed })
}

/// Puts rules at the act's place, and only the rows named: for each a record of its words, which names the
/// record it follows as its source when that one shows, and the row in force with every field the judge reads.
/// The row is stored under the act's proved writer: a tighten, a refresh or a verification never writes over a
/// row another writer put. `alone`: a loosen, which an Owner's yes carries, takes the other writers' rows of the
/// identity at the act's place away in the same batch, so that the looser row is the one in force there.
/// Every row in force is expected as it was read: a change made in between makes the batch stale, and the Gate
/// refuses it.
fn put_rows(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, held: &InForce, rows: &[&RuleRow], alone: bool) -> Result<Batch, Refusal> {
    let by = writer(cx, core);
    let declared = crate::declaration::declared_kinds();
    let record_kind = declared.iter().find(|k| k.name == kinds::RULE).expect("a kind this pack declares");
    let place_bytes = postcard::to_allocvec(&cx.place).expect("a place is plain data");
    let mut batch = Batch::new();
    let mut expected = BTreeSet::new();
    for stands in held.stored.values().flatten() {
        batch = batch.expect(stands.key.clone(), Expected::Version(stands.row.version()));
        expected.insert(stands.key.clone());
    }
    for rule in rows {
        let rule_ref = rule.rule_ref();
        // The row this one follows: the latest stored at the act's own place. Its record's id, with the writer, is part of
        // what makes the new record one of its own, so a rule put again after its record was erased gets a new id.
        let at_place = held.stored.get(&rule_ref).and_then(|rows| rows.iter().find(|stands| stands.row.place == cx.place));
        let replaced = at_place.map(|stands| stands.names.record);
        let replaces = replaced.map(|old| old.0.to_stored().to_vec()).unwrap_or_default();
        let origin = [&place_bytes[..], rule.place.as_bytes(), b"|", rule.channel.as_bytes(), b"|", rule.kind.as_str().as_bytes(), &rule.version.to_be_bytes(), &rule.verified_at.to_be_bytes(), &replaces, &by.writer.id.to_stored()].concat();
        let new = NewRecord {
            place: cx.place,
            text: format!("{}\n{}\n{}", rule.requirement, rule.penalty_note, rule.source.citation),
            fields: [(FIELD_WORDS.to_string(), json(&rule.words()))].into_iter().collect(),
            source: Source::Imported,
            level: level::PRIVATE,
            // A record that does not show cannot be named as a source: the new one would be read by no one.
            written_from: at_place.filter(|stands| stands.words.is_some()).map(|stands| record_key(stands.names.record)).into_iter().collect(),
            origin,
            occurred: None,
        };
        let (record, put) = core.memory().put_record(view, record_kind, &by, new)?;
        batch = batch.and(put);
        let key = RowKey::by_id(kinds::TABLE_RULE_IN_FORCE, rule_row_id(&cx.place, &rule_ref, &by.writer.id));
        let others = held.stored.get(&rule_ref).into_iter().flatten().filter(|stands| alone && stands.row.place == cx.place && stands.key != key);
        batch = others.fold(batch, |batch, stands| batch.delete(stands.key.clone()));
        if expected.insert(key.clone()) {
            batch = batch.expect(key.clone(), view.get(&key).map_or(Expected::Absent, |stands| Expected::Version(stands.version())));
        }
        let draft = Draft::in_form(key, kinds::RULE_IN_FORCE, cx.place, &RuleInForce::of(rule, record)).map_err(|_| Refusal::new(words::ROWS_INVALID, "a row of the rules in force does not encode".to_string()))?;
        batch = batch.put(draft);
    }
    Ok(batch)
}

/// Who writes in this act, as Memory records it: the writer the Gate proved (a human, an agent, the outside);
/// where the core hands none, a person as a human and a machine or a pack as an agent.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person => WriterClass::Human,
        HolderKind::Machine | HolderKind::Pack => WriterClass::Agent,
    };
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class }), at: cx.at }
}

fn change(name: &Name, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, dials: &Dials, change: RulesChange) -> Result<Answer, Refusal> {
    if change.rows.is_empty() || change.rows.len() > MOST_ROWS {
        return Err(Refusal::new(words::TOO_MANY, format!("a change names between 1 and {MOST_ROWS} rows")));
    }
    let held = in_force(view, cx, core, None, true)?;
    let current = held.nearest();
    let by_ref: BTreeMap<RuleRef, &RuleRow> = current.iter().map(|row| (row.rule_ref(), row)).collect();
    if change.rows.iter().map(RuleRow::rule_ref).collect::<BTreeSet<_>>().len() != change.rows.len() {
        return Err(Refusal::new(words::ROWS_INVALID, "a change names one place, channel and kind twice".to_string()));
    }
    let next = with_change(&current, &change.rows);
    seed::validate_change(&change.rows, &next, &dials.strict_place).map_err(|why| Refusal::new(words::ROWS_INVALID, why))?;
    let class = classify(&current, &next);
    // COMP-I2: only a tightening or a refresh lands at once; a looser row waits for an Owner through `loosen`. A
    // row whose words do not show cannot be ordered against (its requirement is not read): only `loosen` replaces it.
    if name == &verbs::RULES_TIGHTEN && class == ChangeClass::LooseningOrUnordered {
        return Err(Refusal::new(words::NOT_TIGHTER, "this change lets a send through that the rows in force ask for, or cannot be ordered; compliance.rules.loosen takes it, with an Owner's yes".to_string()));
    }
    // Each row against the nearest row in force of its identity: stored as it stands (nothing to write), the
    // seed's row as it stands (stored now), a replacement (the next version, the verification kept), or new (its
    // verification not after the act's moment).
    let mut moved = Vec::new();
    for row in &change.rows {
        let stored = held.held(&row.rule_ref());
        if class == ChangeClass::LooseningOrUnordered && stored.is_some_and(|stands| stands.row.place != cx.place) {
            return Err(stored_wider());
        }
        match by_ref.get(&row.rule_ref()) {
            Some(stands) if *stands == row && stored.is_some() => continue,
            Some(stands) if *stands == row => {}
            Some(stands) => replaces(stands, row, stored.is_none_or(|held| held.words.is_some())).map_err(|why| Refusal::new(words::ROWS_INVALID, why))?,
            None if row.verified_at > cx.at.0 / 1000 => return Err(Refusal::new(words::VERIFIED_IN_FUTURE, "verified_at is a nonzero past or present Unix second".to_string())),
            None => {}
        }
        moved.push(row);
    }
    // Only the rows named are stored: nothing copies the seed or a wider place's rows here.
    answer(&Changed { class, rows_put: moved.len() as u32 }, put_rows(cx, view, core, &held, &moved, name == &verbs::RULES_LOOSEN)?)
}

fn verify(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, dials: &Dials, args: VerifyArgs) -> Result<Answer, Refusal> {
    if args.rows.is_empty() || args.rows.len() > MOST_ROWS {
        return Err(Refusal::new(words::TOO_MANY, format!("a verification names between 1 and {MOST_ROWS} rows")));
    }
    let held = in_force(view, cx, core, None, true)?;
    let current = held.nearest();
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
        if held.held(&checked.rule).is_some_and(|stands| stands.row.place != cx.place) {
            return Err(stored_wider());
        }
        // A verification writes the rule's record again with its new source: the words it keeps must show.
        if held.held(&checked.rule).is_some_and(|stands| stands.words.is_none()) {
            return Err(Refusal::new(words::ROWS_INVALID, "the words of this row do not show (its record is archived, deleted or withheld); restore the record, or replace the row through compliance.rules.loosen".to_string()));
        }
        if row.version != checked.expected_version {
            return Err(Refusal::new(words::ROWS_INVALID, "expected_version does not match the row in force".to_string()));
        }
        row.source = checked.source.clone();
        row.verified_at = checked.verified_at;
        changed.push(row);
    }
    let next = with_change(&current, &changed);
    seed::validate_change(&changed, &next, &dials.strict_place).map_err(|why| Refusal::new(words::ROWS_INVALID, why))?;
    let to_put: Vec<&RuleRow> = changed.iter().collect();
    answer(&Verified { rows_verified: changed.len() as u32 }, put_rows(cx, view, core, &held, &to_put, false)?)
}

/// A row stored at a wider place binds from there: a verification or a looser row at the act's place would write
/// a copy and change no verdict, so the answer would say a thing that did not happen.
fn stored_wider() -> Refusal {
    Refusal::new(words::NO_SUCH_RULE, "this row is stored at a wider place than this act's and binds from there; verify or loosen it at the place it is stored at".to_string())
}

/// The four claim verbs. `mark`, `basis.put` and `place.observe` state one claim on the person's entity, at the
/// act's place; `unmark` withdraws the governed claim.
fn claim(name: &Name, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &[u8]) -> Result<Answer, Refusal> {
    if name == &verbs::GOVERNED_UNMARK {
        return unmark(cx, view, core, decode(args)?);
    }
    // A human's own statement, or what an agent, a machine or a pack reasoned from the rows it holds: the source
    // follows the proved writer's class (Memory refuses a person's statement from an act no human made).
    let writer = writer(cx, core);
    let stated = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Inferred };
    // `one_per`: the part of the value that, with the subject and the kind, names the ONE standing claim: a mark's
    // worker (two packs that work one person hold two marks), a basis's channel.
    let (kind, subject, value, one_per, source, written_from) = if name == &verbs::GOVERNED_MARK {
        let a: MarkArgs = decode(args)?;
        (kinds::GOVERNED, a.subject, json(&GovernedValue { worked_by: a.worked_by.clone() }), Some(a.worked_by), stated, Vec::new())
    } else if name == &verbs::BASIS_PUT {
        let a: BasisArgs = decode(args)?;
        if a.evidence.len() > MOST_ROWS {
            return Err(Refusal::new(words::TOO_MANY, format!("more than {MOST_ROWS} evidence rows")));
        }
        (kinds::BASIS, a.subject, json(&a.basis), Some(normalize_token(&a.basis.channel)), stated, a.evidence)
    } else if name == &verbs::PLACE_OBSERVE {
        let a: PlaceArgs = decode(args)?;
        (kinds::PLACE, a.subject, json(&a.observed), None, Source::Observed, Vec::new())
    } else {
        return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no entry {name}")));
    };
    // One standing claim per person, kind and lane (a mark: per worker; a basis: per channel). The same value
    // again writes nothing; a changed one withdraws the standing claim, and the new one is stated in the same act.
    let mut batch = Batch::new();
    if let Some(lane) = one_per {
        for (standing, body) in standing_claims(view, cx, subject, &kind) {
            let same_lane = if kind == kinds::GOVERNED {
                serde_json::from_str::<GovernedValue>(&body.value).is_ok_and(|v| v.worked_by == lane)
            } else {
                serde_json::from_str::<BasisValue>(&body.value).is_ok_and(|v| normalize_token(&v.channel) == lane)
            };
            if same_lane && body.value == value {
                return answer(&Claimed { claim: standing }, Batch::new());
            }
            if same_lane {
                batch = batch.and(core.memory().withdraw_claim(view, &writer, &claim_key(subject, standing))?);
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
    let (claim, stated) = core.memory().state_claim(view, kind_decl, &writer, new)?;
    answer(&Claimed { claim }, batch.and(stated))
}

/// The believed claims of `kind` on `subject` that the act's view shows (a claim's key starts with its subject).
fn standing_claims(view: &dyn View, cx: &ActContext, subject: EntityId, kind: &Name) -> Vec<(ClaimId, ClaimBody)> {
    let on_subject = view.scan(&TABLE_CLAIM, &subject.0.to_stored());
    let of_kind = on_subject.into_iter().filter(|(_, row)| &row.kind == kind && cx.place.is_inside(&row.place));
    let read = of_kind.filter_map(|(key, row)| Some((claim_of_key(&RowKey::new(TABLE_CLAIM, key))?.1, row.read::<ClaimBody>()?)));
    read.filter(|(_, body)| body.subject == subject && body.belief == BeliefState::Believed).collect()
}

/// Withdraws the claim `mark` stated, by Memory's own move in this act: only a believed claim of kind
/// `compliance.governed` on the person named, read through the act's view, and only for the mark's own writer or
/// for the pack its `worked_by` names, acting as itself. Who calls is the writer the Gate proved, never a word of
/// the input. Anything else answers the one word of a claim that is not there.
// NEED COMP-CC4: a body is not told that its caller is an Owner, so an Owner takes another writer's mark away
// with Memory's own `memory.withdraw_claim`, not with this verb.
fn unmark(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: UnmarkArgs) -> Result<Answer, Refusal> {
    let by = writer(cx, core);
    let works = |body: &ClaimBody| serde_json::from_str::<GovernedValue>(&body.value).ok().and_then(|mark| Name::parse(&mark.worked_by).ok()).is_some_and(|pack| cx.is_own_act_of(&pack));
    let theirs = |body: &ClaimBody| body.predicate == kinds::GOVERNED && (body.writer.id == by.writer.id || works(body));
    if !standing_claims(view, cx, a.subject, &kinds::GOVERNED).iter().any(|(standing, body)| standing == &a.claim && theirs(body)) {
        return Err(Refusal::new(words::NO_SUCH_CLAIM, "no governed claim of that id stands on that person here that this caller marked or works".to_string()));
    }
    answer(&Claimed { claim: a.claim }, core.memory().withdraw_claim(view, &by, &claim_key(a.subject, a.claim))?)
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
