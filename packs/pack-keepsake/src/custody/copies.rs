//! Direct releases and the record of answered reads written by the Gate.

use super::*;
use crate::NO_PARENT_COPY;
use crate::forms::CopyReply;
use core_pack_api::ReadLogged;

pub(super) fn release(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
    parent_only: bool,
) -> Result<Answer, Refusal> {
    let WhichArgs { id } = decode_strict(args_bytes)?;
    let caller = direct_person(cx, core)?;
    if parent_only && cx.settings.get(&NO_PARENT_COPY) == Some(&Value::Bool(true)) {
        return Err(unavailable("keepsake.no_parent_copy is on"));
    }
    let (_, kept) = read_visible_kept(cx, view, core, id)
        .ok_or_else(|| unavailable("keepsake is unavailable at this place"))?;
    // The Gate proves standing and power. The person's own row can be outside this place.
    if parent_only && kept.parent(caller.id).is_none() {
        return Err(not_parent("caller is not a named parent of this keepsake"));
    }
    let bytes = file_bytes(view, core, &kept_key(id), &kept.root.file)?;
    let taken = CopyTaken {
        who: caller.id,
        at: cx.at,
    };
    let record = kept.to_read_reply(view, core, Some((cx.act, taken)));
    Ok(Answer {
        output: encode_postcard(&CopyReply { record, bytes }),
        ..Answer::default()
    })
}

pub(super) fn history(
    view: &dyn View,
    id: Id,
    place: Place,
    current: Option<(Id, CopyTaken)>,
) -> Vec<CopyTaken> {
    let mut releases = Vec::new();
    for (key, row) in view.scan(&kinds::COPY_RECORD, &[]) {
        if row.kind != kinds::COPY_RECORD || row.place != place {
            continue;
        }
        let Some(act) = Id::from_stored(&key) else {
            continue;
        };
        let Some(log) = ReadLogged::read(&row) else {
            continue;
        };
        if (log.verb != verbs::PARENT_COPY && log.verb != verbs::COPY) || log.actor != log.for_whom
        {
            continue;
        }
        let Some(who) = log.actor.person_id() else {
            continue;
        };
        if decode_strict(&log.asked) == Ok(WhichArgs { id }) {
            releases.push((act, CopyTaken { who, at: log.at }));
        }
    }
    project(releases, current)
}

fn project(mut releases: Vec<(Id, CopyTaken)>, current: Option<(Id, CopyTaken)>) -> Vec<CopyTaken> {
    // The Gate commits this act's row after the body answers. Merge by act, never by person or time.
    if let Some((act, taken)) = current {
        releases.retain(|(other, _)| *other != act);
        releases.push((act, taken));
    }
    releases.sort_by_key(|(act, taken)| (taken.at, act.to_stored()));
    releases.into_iter().map(|(_, taken)| taken).collect()
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn precommit_copy_matches_committed_history_even_with_ties(
            events in proptest::collection::vec((0u8..3, 0u64..4), 1..32),
        ) {
            let mut acts: Vec<_> = events.into_iter().enumerate().map(|(i, (person, at))| {
                let act = Id::of(Purpose::new("keepsake.test.act"), &[&i.to_le_bytes()]);
                let who = Id::of(Purpose::new("keepsake.test.person"), &[&[person]]);
                (act, CopyTaken { who, at: Moment(at) })
            }).collect();
            let expected: BTreeMap<_, _> = acts.iter()
                .map(|(act, taken)| ((taken.at, act.to_stored()), *taken)).collect();
            let ordered: Vec<_> = expected.into_values().collect();
            let current = acts.pop();
            prop_assert_eq!(project(acts.clone(), current), ordered.clone());
            acts.extend(current);
            acts.reverse();
            prop_assert_eq!(project(acts.clone(), current), ordered.clone());
            prop_assert_eq!(project(acts, None), ordered);
        }
    }
}
