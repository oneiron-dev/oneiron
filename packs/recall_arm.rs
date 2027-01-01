// Both graph and physics provide their own Reader and document scoring in src/corpus.rs.
// The Gate declaration, admitted corpus, seed exclusions and output limits stay in lockstep.
use crate::{INPUT_REFUSED, PACK, PACK_TEXT, VERSION, arms, refused};
use core_pack_api::base::register::Refusal;
use core_pack_api::base::{Id, register::Name};
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER, STEWARD};
use core_pack_api::rows::memory::{
    ClaimBody, EntityBody, EntityId, Filter, RecordBody, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
    WriterClass, occurred_of,
};
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, FileDecl,
    HookOutcome, HookPoint, Pin, PlaceFrom, RolePreset, ShownTo, VerbDecl, VerbMark,
};
use forms_recall_ranking::{ArmAsked, ArmFinds, ArmRow, ArmRows, Clock, TimeWindow, names};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.verbs = arms::ALL
        .map(|verb| VerbDecl {
            place: PlaceFrom::Input,
            shows_to: ShownTo::Input {
                people: true,
                contacts: true,
            },
            answer_not_kept: true,
            ..VerbDecl::read(verb, names::ARM_ASKED, names::ARM_ROWS)
        })
        .into();
    d.verb_marks = arms::ALL
        .map(|verb| (verb, VerbMark::RequiresReadSight))
        .into();
    d.words.role_presets = [MEMBER, STEWARD, DELEGATE]
        .map(|role| RolePreset {
            role,
            powers: arms::ALL.into(),
        })
        .into();
    d.words.error_words = vec![INPUT_REFUSED];
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<ArmAsked>(names::ARM_ASKED);
    w.form::<ArmFinds>(names::ARM_ROWS);
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(refused()),
    }
}

impl CompiledBody for Reader {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input)?;
        if !arms::ALL.contains(name)
            || frame.place.is_none()
            || frame.amount.is_some()
            || frame.payer.is_some()
            || !frame.recipients.is_empty()
        {
            return Err(refused());
        }
        let asked: ArmAsked = decode(&frame.args)?;
        core.reads_end_by(None);
        let found = read(name, view, core, &asked);
        Ok(Answer {
            output: postcard::to_allocvec(&found).map_err(|_| refused())?,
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
        Err(refused())
    }
}

const DEFAULT_MAX_CORPUS: usize = 2_048;

pub(crate) type Hits = Vec<(usize, f32)>;
#[derive(Debug)]
pub(crate) struct Expired;
pub(crate) type Work<T> = Result<T, Expired>;
pub(crate) type Check<'a> = &'a dyn Fn() -> Work<()>;

pub(crate) fn option(asked: &ArmAsked, key: &str, default: usize, min: usize, max: usize) -> usize {
    asked
        .with
        .get(key)
        .and_then(|s| s.parse::<i64>().ok())
        .map_or(default, |i| i.clamp(min as i64, max as i64) as usize)
}

fn within(window: TimeWindow, learned: Moment, occurred: Option<Window>) -> bool {
    let span = Window {
        from: window.from_ms.map(Moment),
        until: window.until_ms.map(Moment),
    };
    let learned = span.contains(learned);
    let occurred = occurred.is_some_and(|time| time.meets(&span));
    match window.clock {
        Clock::Learned => learned,
        Clock::Occurred => occurred,
        Clock::Both => learned && occurred,
        Clock::Either => learned || occurred,
    }
}

fn text(
    core: &dyn CoreCalls,
    view: &dyn View,
    key: &RowKey,
    row: &Row,
) -> Option<(String, Option<WriterClass>)> {
    if key.table == TABLE_RECORD {
        let record = row.read::<RecordBody>()?;
        return Some((record.text, Some(record.writer.class)));
    }
    if key.table == TABLE_CLAIM {
        let claim = row.read::<ClaimBody>()?;
        return Some((
            format!("{} {}", claim.predicate, claim.value),
            Some(claim.writer.class),
        ));
    }
    let mut label = row.read::<EntityBody>()?.label;
    if let Some(doc) =
        Id::from_stored(&key.key).and_then(|id| core.memory().read_document(view, EntityId(id)))
    {
        if !label.is_empty() && !doc.is_empty() {
            label.push('\n');
        }
        label.push_str(&doc);
    }
    Some((label, None))
}

fn read(name: &Name, view: &dyn View, core: &dyn CoreCalls, asked: &ArmAsked) -> ArmRows {
    if asked.question.trim().is_empty() {
        return ArmRows::default();
    }
    let check = || {
        if view.past_deadline() {
            Err(Expired)
        } else {
            Ok(())
        }
    };
    scan(view, core, asked, &check)
        .and_then(|(docs, capped)| rank(name, asked, docs, capped, &check))
        .unwrap_or_else(|_| ArmRows {
            rows: vec![],
            stopped_at_limit: true,
        })
}

// No unfiltered count, row or key goes into the room. Read one past the
// remaining budget to distinguish a full scan from a cut one.
type Documents = BTreeMap<RowKey, Document>;
fn scan(
    view: &dyn View,
    core: &dyn CoreCalls,
    asked: &ArmAsked,
    check: Check<'_>,
) -> Work<(Documents, bool)> {
    let mut remaining = option(asked, "max_corpus", DEFAULT_MAX_CORPUS, 1, 4_096);
    let mut docs = Documents::new();
    // Memory's Filter accepts one place. Push each branch of the union
    // down before the cut; an unrelated world must not consume the budget.
    let mut places: BTreeSet<_> = asked.inside.iter().copied().map(Some).collect();
    if places.is_empty() {
        places.insert(None);
    }
    let mut filter = Filter {
        kinds: asked.kinds.clone(),
        ..Default::default()
    };
    for table in [TABLE_RECORD, TABLE_CLAIM, TABLE_ENTITY] {
        let mut scanned = BTreeSet::new();
        for &place in &places {
            check()?;
            filter.inside = place;
            // Overlapping places may return the same keys. Allow for those
            // keys in the lookahead but charge each only once.
            let limit = remaining + scanned.len() + 1;
            for (i, seen) in core
                .memory()
                .read_rows(view, &table, &filter, limit)
                .into_iter()
                .enumerate()
            {
                if i % 32 == 0 {
                    check()?;
                }
                let (key, row) = (seen.key, seen.row);
                if !filter.selects(&row) || !scanned.insert(key.clone()) {
                    continue;
                }
                if remaining == 0 {
                    return Ok((docs, true));
                }
                remaining -= 1;
                let time = occurred_of(&table, &row);
                if asked
                    .window
                    .is_some_and(|w| !within(w, row.stamp.when, time))
                {
                    continue;
                }
                let at = time
                    .and_then(|t| t.from.or(t.until))
                    .unwrap_or(row.stamp.when);
                if let Some((text, writer)) =
                    text(core, view, &key, &row).filter(|(s, _)| !s.trim().is_empty())
                {
                    docs.insert(key, document(at, text, writer));
                }
            }
        }
    }
    Ok((docs, false))
}

pub(super) fn rank(
    name: &Name,
    asked: &ArmAsked,
    docs: Documents,
    capped: bool,
    check: Check<'_>,
) -> Work<ArmRows> {
    check()?;
    if docs.is_empty() || asked.question.trim().is_empty() {
        return Ok(ArmRows {
            rows: vec![],
            stopped_at_limit: capped,
        });
    }
    let limit = asked.rows.filter(|&n| n > 0).unwrap_or(64).min(512) as usize;
    let (keys, values): (Vec<_>, Vec<_>) = docs.into_iter().unzip();
    let mut excluded = BTreeSet::new();
    let seeds: Vec<_> = asked
        .seeds
        .iter()
        .filter_map(|key| keys.binary_search(key).ok())
        .filter(|&id| excluded.insert(id))
        .collect();
    // Request one extra non-seed hit to distinguish a full page from a truncated one.
    let k = (limit + seeds.len() + 1).min(keys.len());
    let (hits, arm_capped) = search(name, asked, values, &seeds, k, check)?;
    check()?;
    let mut rows: Vec<_> = hits
        .into_iter()
        .filter(|&(i, s)| s.is_finite() && s > 0.0 && excluded.insert(i))
        .map(|(i, score)| ArmRow {
            key: keys[i].clone(),
            score,
        })
        .collect();
    rows.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    let stopped_at_limit = capped || arm_capped || rows.len() > limit;
    rows.truncate(limit);
    Ok(ArmRows {
        rows,
        stopped_at_limit,
    })
}
