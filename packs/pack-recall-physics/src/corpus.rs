//! The only boundary between Memory and the numerical code.
use crate::{arms, spinor, triband};
use core_pack_api::CoreCalls;
use core_pack_api::base::{Id, register::Name};
use core_pack_api::rows::memory::{
    ClaimBody, EntityBody, EntityId, Filter, RecordBody, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
    occurred_of,
};
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Row, RowKey, View};
use forms_recall_ranking::{ArmAsked, ArmRow, ArmRows, Clock, TimeWindow};
use std::collections::{BTreeMap, BTreeSet};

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

fn text(core: &dyn CoreCalls, view: &dyn View, key: &RowKey, row: &Row) -> Option<String> {
    if key.table == TABLE_RECORD {
        return Some(row.read::<RecordBody>()?.text);
    }
    if key.table == TABLE_CLAIM {
        let claim = row.read::<ClaimBody>()?;
        return Some(format!("{} {}", claim.predicate, claim.value));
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
    Some(label)
}

pub(super) fn read(
    name: &Name,
    view: &dyn View,
    core: &dyn CoreCalls,
    asked: &ArmAsked,
) -> ArmRows {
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
type Documents = BTreeMap<RowKey, (Moment, String)>;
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
                if let Some(text) = text(core, view, &key, &row).filter(|s| !s.trim().is_empty()) {
                    docs.insert(key, (at, text));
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
    let (times, texts): (Vec<_>, Vec<_>) = values.into_iter().unzip();
    let mut excluded = BTreeSet::new();
    let seeds: Vec<_> = asked
        .seeds
        .iter()
        .filter_map(|key| keys.binary_search(key).ok())
        .filter(|&id| excluded.insert(id))
        .collect();
    let k = (limit + seeds.len() + 1).min(keys.len());
    let (hits, arm_capped) = if [
        arms::PHYSICS_TRIBAND,
        arms::PHYSICS_SLEEP,
        arms::PHYSICS_SEEDED,
        arms::PHYSICS_FAST,
    ]
    .contains(name)
    {
        let seconds: Vec<_> = times.iter().map(|at| at.0 as f64 / 1000.0).collect();
        (
            triband::search(name, asked, &texts, &seconds, &seeds, k, check)?,
            false,
        )
    } else {
        spinor::search(name, asked, &texts, None, &seeds, k, check)?
    };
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
