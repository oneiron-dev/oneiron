// PORTED FROM crates/oneiron/src/skill/call.rs @ fc850abbb26 (a callable resolved by exact hash; it is not run here)
// PORTED FROM crates/oneiron/src/skill_hub/site.rs @ fc850abbb26 (site skills found by a page's exact origin)
//! The reads: one version, the versions at a place, the versions in use that fit a task's words, the loads
//! recorded, and a callable resolved for its runner. A read answers what the act's view gives and nothing more.

use super::tree::PinnedFiles;
use super::{Act, Version, decode, encode, file_key, no_such_skill, refuse};
use crate::board_section::{Cell, CellValue, Count, Part, STATUS_IN_USE, SectionAnswer, SectionRequest, TypedRow, WhoFilter, window};
use crate::callable::{Ancestor, GuestTier, callable_script, callable_tier, matches_shape};
use crate::forms::{CallArgs, FileRow, FindArgs, GetArgs, Got, ListArgs, LoadSeen, LoadsArgs, Origin, RANK_CANDIDATES_AT_MOST, RankAnswer, RankCandidate, RankRequest, Resolved, SkillFound, SkillState, Tier};
use crate::site_folder::{SITE_FILE, SiteFolder, SitePage};
use crate::skill_file::CallTarget;
use crate::{NO_FILLER, keys, kinds, port, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Query, TABLE_ENTITY};
use core_pack_api::rows::store::{BlobHash, ByteRange};
use core_pack_api::{Answer, PortAnswer, PortCall};
use std::collections::BTreeMap;

/// The most loads one call of `skills.loads` answers.
pub const LOADS_AT_MOST: usize = 4096;

/// A token of the index line is counted as four bytes.
// CHOICE[skills-line]: the old code named no measure for the one line; four bytes a token is the plain estimate.
const BYTES_PER_TOKEN: usize = 4;

pub(super) fn read<T: serde::Serialize>(output: &T) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), ..Answer::default() })
}

fn at_most(asked: Option<u32>) -> usize {
    asked.map_or(RANK_CANDIDATES_AT_MOST, |count| (count as usize).min(RANK_CANDIDATES_AT_MOST))
}

pub(crate) fn hash_bytes(hex: &str) -> Option<[u8; 32]> {
    let mut bytes = [0u8; 32];
    if hex.len() != 64 {
        return None;
    }
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

/// The bytes of one file of a version, read whole through the core: the act's view must give the file's row.
pub(crate) fn file_bytes(act: &Act, id: Id, number: u32, file: &FileRow) -> Result<Vec<u8>, Refusal> {
    let hash = BlobHash(hash_bytes(&file.hash).ok_or_else(no_such_skill)?);
    act.core.read_blob(act.view, &file_key(id, number), &hash, ByteRange { from: 0, len: file.len })
}

/// The bytes of the file of a version at `path`; `None`: the version has no such file.
fn file_at(act: &Act, id: Id, path: &str) -> Option<Result<Vec<u8>, Refusal>> {
    let (number, file) = super::files_visible_at(act.view, &act.cx.place, id)
        .into_iter()
        .find(|(_, file)| file.path == path)?;
    Some(file_bytes(act, id, number, &file))
}

/// Ceilings in code on the texts a caller hands a read: they keep the process alive and are no policy.
pub const WORDS_MAX_BYTES: usize = 64 * 1024;
pub const PAGE_MAX_BYTES: usize = 8 * 1024;
pub const ARGUMENTS_MAX_BYTES: usize = 1024 * 1024;

fn within(text: &str, max: usize, what: &str) -> Result<(), Refusal> {
    if text.len() > max { refuse(words::PAST_CEILING, format!("{what} has at most {max} bytes")) } else { Ok(()) }
}

/// `skills.get`; with `text`, the version's pinned files whole.
pub(crate) fn get(act: &Act, args: GetArgs) -> Result<Answer, Refusal> {
    let version = act.version_visible(args.skill).ok_or_else(no_such_skill)?;
    let whole = args.text.then(|| PinnedFiles::read(act, &version)).transpose()?;
    let (text, files) = whole.map(PinnedFiles::into_parts).unzip();
    read(&Got {
        seen: version.seen(),
        also: version.also(),
        replaced_by: version.state.replaced_by.clone(),
        text,
        files: files.unwrap_or_default(),
        intent: version.meta.intent,
        goal_key: version.meta.goal_key,
        goal_revision: version.meta.goal_revision,
        continues: version.meta.continues,
    })
}

/// `skills.list`.
pub(crate) fn list(act: &Act, args: ListArgs) -> Result<Answer, Refusal> {
    let wanted = |version: &Version| {
        args.name.as_ref().is_none_or(|name| &version.name == name)
            && if args.states.is_empty() { version.state.state == SkillState::InUse } else { args.states.contains(&version.state.state) }
    };
    let seen: Vec<_> = act
        .versions_visible()
        .iter()
        .filter(|version| wanted(version))
        .take(at_most(args.count))
        .map(Version::seen)
        .collect();
    read(&seen)
}

/// `skills.find`: the versions in use that the core's search finds by the task's words, or, for a page, the site
/// skills whose `site.json` names the page's exact origin; ranked by the filler of `skills.rank` when one is named.
pub(crate) fn find(act: &Act, args: FindArgs) -> Result<Answer, Refusal> {
    within(&args.words, WORDS_MAX_BYTES, "the words of a find")?;
    within(args.page.as_deref().unwrap_or(""), PAGE_MAX_BYTES, "a page's address")?;
    let limit = at_most(args.count);
    let in_use = in_use_by_words(act, &args.words);
    let mut found: Vec<&Version> = in_use.iter().collect();
    if let Some(page) = &args.page {
        // Only the exact origin in `site.json` matches; a page that does not read matches no skill.
        let page = SitePage::parse(page).ok();
        found.retain(|version| {
            let site = file_at(act, version.id, SITE_FILE).and_then(Result::ok);
            matches!((&page, site), (Some(page), Some(site)) if SiteFolder::read(&site).matches(page))
        });
    }
    found.truncate(limit);
    let scores = scores(act, &args, &found);
    // A scored version comes before every unscored one; equal scores and the unscored keep the search's order.
    let mut order: Vec<(usize, &Version)> = found.into_iter().enumerate().collect();
    order.sort_by_key(|(place, version)| (std::cmp::Reverse(scores.get(&version.id).map(|score| (1, *score)).unwrap_or((0, 0))), *place));
    let answer: Vec<SkillFound> = order.into_iter().map(|(_, version)| SkillFound { seen: version.seen(), line: index_line(act, version), score: scores.get(&version.id).copied() }).collect();
    read(&answer)
}

/// The versions in use that the core's search finds by `words`, in the search's own order (by score, then by
/// key); with no word, every version in use, in key order. The cut is the body's, after hits of other kinds dropped.
fn in_use_by_words(act: &Act, words: &str) -> Vec<Version> {
    let mut in_use = BTreeMap::new();
    let mut places = BTreeMap::<_, Vec<_>>::new();
    for version in act.versions_visible() {
        if version.state.state == SkillState::InUse {
            places
                .entry(version.name.clone())
                .or_default()
                .push(version.row.place);
            in_use.insert(version.id, version);
        }
    }
    // Shadow before matching words: a hit on the wider version alone cannot bypass an override.
    in_use.retain(|_, version| {
        let here = &version.row.place;
        !places[&version.name]
            .iter()
            .any(|at| at != here && at.is_inside(here) && act.cx.place.is_inside(at))
    });
    if words.trim().is_empty() {
        return in_use.into_values().collect();
    }
    let query = Query {
        words: Some(words.to_owned()),
        vector: None,
        vector_space: None,
        tables: vec![TABLE_ENTITY],
        limit: 0,
        inside: Vec::new(),
    };
    let mut hits: Vec<(f32, Id)> = act.memory().plain_search(act.view, &query).into_iter().filter_map(|hit| Some((hit.hit.score, Id::from_stored(&hit.hit.row.key)?))).filter(|(_, id)| in_use.contains_key(id)).collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().filter_map(|(_, id)| in_use.remove(&id)).collect()
}

fn index_line(act: &Act, version: &Version) -> String {
    let line = format!("{}: {}", version.name, version.meta.description);
    let mut cut = line.len().min(act.bound(&keys::INDEX_LINE_TOKENS).saturating_mul(BYTES_PER_TOKEN));
    while !line.is_char_boundary(cut) {
        cut -= 1;
    }
    line[..cut].to_owned()
}

/// The entry of the board's port `board.section`: the skills in use that the turn's message finds, as typed rows.
/// The section rides the query part: on the state part it answers no rows. A row's cells are data the board
/// draws as quoted text; nothing of a skill's text is an instruction to whoever reads the frame.
pub(crate) fn board_section(act: &Act, request: SectionRequest) -> Result<Answer, Refusal> {
    let message = request.message.as_deref().unwrap_or("");
    within(message, WORDS_MAX_BYTES, "the message of a turn")?;
    let shows_status = request.layout.status.is_empty() || request.layout.status.iter().any(|status| status == STATUS_IN_USE);
    if request.part != Part::Query || message.trim().is_empty() || !shows_status {
        return read(&SectionAnswer::default());
    }
    // Whose rows: the reader's own or one person's, by the version's writer. A class or a group is not told to a
    // body, so such a filter shows no row here.
    let of_whom = |version: &Version| match &request.layout.who {
        None => true,
        Some(WhoFilter::Mine) => version.row.stamp.who == act.cx.for_whom.id,
        Some(WhoFilter::Actor(id)) => &version.row.stamp.who == id,
        Some(WhoFilter::Class(_) | WhoFilter::Group(_)) => false,
    };
    let found: Vec<Version> = in_use_by_words(act, message).into_iter().filter(of_whom).take(RANK_CANDIDATES_AT_MOST).collect();
    let shown = window(found.iter().map(|version| super::skill_key(version.id)).collect(), &request);
    let rows = found
        .iter()
        .filter(|version| shown.contains(&super::skill_key(version.id)))
        .map(|version| TypedRow {
            key: super::skill_key(version.id),
            cells: vec![Cell { label: "skill".into(), value: CellValue::Text(index_line(act, version)) }, Cell { label: "version".into(), value: CellValue::Text(version.meta.version.clone()) }],
            verbs: vec![crate::verbs::GET, crate::verbs::LOAD],
            pinned: false,
        })
        .collect();
    let total = found.len() as u64;
    read(&SectionAnswer { rows, total, counts: vec![Count { label: STATUS_IN_USE.into(), count: total, rows: Vec::new() }] })
}

/// The scores of the filler `skills.rank.filler` names, for the versions found. No filler named, a filler that
/// is not there, is held or refuses, and an answer that does not read give no score: a filler never fails a find.
fn scores(act: &Act, args: &FindArgs, found: &[&Version]) -> BTreeMap<Id, i64> {
    let mut scores = BTreeMap::new();
    let Some(filler) = act.name(&keys::RANK_FILLER).filter(|filler| filler != &NO_FILLER && !found.is_empty()) else { return scores };
    let request = RankRequest { task_type: args.task_type.clone(), found: found.iter().map(|version| RankCandidate { skill: version.id, name: version.name.clone(), hash: version.meta.hash.clone() }).collect() };
    let to = PortCall::new(port::RANK, port::SCORE).filled_by(filler);
    if let PortAnswer::Answered(bytes) = act.core.call_port(&to, &encode(&request), None)
        && let Ok(answer) = decode::<RankAnswer>(&bytes, "the filler's answer")
    {
        // A score for a version that was not handed in is dropped, and so is a second score for one version.
        for score in answer.scores.into_iter().take(RANK_CANDIDATES_AT_MOST) {
            if found.iter().any(|version| version.id == score.skill) {
                scores.entry(score.skill).or_insert(score.score);
            }
        }
    }
    scores
}

/// `skills.loads`: what each run was shown, by run, by version or both.
pub(crate) fn loads(act: &Act, args: LoadsArgs) -> Result<Answer, Refusal> {
    let prefix = args.skill.map(|skill| [skill.to_stored().as_slice(), b"/load/"].concat()).unwrap_or_default();
    let seen: Vec<LoadSeen> = act
        .view
        .scan(&kinds::LOAD_ROW, &prefix)
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&act.cx.place))
        .filter_map(|(_, row)| row.read_in_form::<LoadSeen>().ok())
        .filter(|load| args.run.is_none_or(|run| load.run == run))
        // A load names its version's hash: it is given only to a reader who is shown the version.
        .filter(|load| act.stored_visible(load.skill).is_some())
        .take(LOADS_AT_MOST)
        .collect();
    read(&seen)
}

/// `skills.call`: a callable in use, resolved by exact hash to its program with the arguments of this call and to
/// its sandbox tier. Nothing is run here: the runner makes the program's calls as its caller's own acts.
pub(crate) fn call(act: &Act, args: CallArgs) -> Result<Answer, Refusal> {
    within(&args.arguments, ARGUMENTS_MAX_BYTES, "the arguments of a call")?;
    let version = act.version_visible(args.skill).ok_or_else(no_such_skill)?;
    if version.meta.hash != args.hash {
        return refuse(words::HASH_MOVED, "the hash named is not the hash of this version");
    }
    if version.state.state != SkillState::InUse {
        return refuse(words::NOT_IN_USE, format!("a version that is {:?} is not called", version.state.state));
    }
    let Some((target, arguments, returns)) = version.meta.call.clone() else {
        return refuse(words::NOT_CALLABLE, "this version is no callable");
    };
    let unfit = || Refusal::new(words::ARGUMENTS_UNFIT, "the arguments do not fit the callable's declared shape");
    let given: serde_json::Value = serde_json::from_str(&args.arguments).map_err(|_| unfit())?;
    let shape: serde_json::Value = serde_json::from_str(&arguments).map_err(|_| unfit())?;
    if !matches_shape(&given, &shape) {
        return Err(unfit());
    }
    let (script, verb) = match target {
        CallTarget::Reference(path) => {
            let bytes = file_at(act, version.id, &path).ok_or_else(no_such_skill)??;
            let source = String::from_utf8(bytes)
                .map_err(|_| Refusal::new(words::NOT_CALLABLE, "the program is not UTF-8"))?;
            (callable_script(&given, &source).map_err(|_| unfit())?, None)
        }
        CallTarget::Verb { verb } => (String::new(), Some(verb)),
    };
    // Foreign when it or any ancestor was taken from outside; an ancestor that is not shown fails the walk.
    let ancestor = |version: &Version| Ancestor {
        imported: !matches!(version.meta.origin, Origin::Written | Origin::FromTalk),
        parent: version.parent(),
        also: version.also(),
    };
    let tier = callable_tier(&version.id, ancestor(&version), |id| {
        act.stored_visible(*id).map(|parent| ancestor(&parent))
    })
    .map_err(|fault| {
        let why = format!("the ancestry of this callable does not read: {fault:?}");
        Refusal::new(words::NOT_CALLABLE, why)
    })?;
    let tier = if tier == GuestTier::Foreign { Tier::Foreign } else { Tier::Native };
    read(&Resolved {
        skill: version.id,
        hash: args.hash,
        script,
        tier,
        returns,
        verb,
    })
}
