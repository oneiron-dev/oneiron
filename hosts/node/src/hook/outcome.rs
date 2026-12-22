//! Private end joins. The turn, not a session cursor or the last file in
//! the directory, is the key. No part of the conversation is copied here.
use super::{frame, stream::TIERS, *};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub fn audience(scope: &Value) -> Value {
    json!([
        scope["person"],
        scope["place"],
        scope["room"],
        scope["table"]
    ])
}

/// Re-enter the ordinary reader's door. A start expansion checks the
/// current version, while a later citation can refer to a pinned revision.
pub(super) fn body(
    hook: &Hook,
    kind: &str,
    id: &str,
    version: &Value,
    limit: usize,
) -> Option<(String, bool)> {
    if version.is_null() || id.is_empty() {
        return None;
    }
    match kind {
        "note" => {
            let at = if limit == 0 { version } else { &Value::Null };
            let args = document_slice(&json!(id), at, 0, limit.max(1) as u64);
            let answer = hook.call("memory.read_document_at", &args).ok()?;
            let doc = &answer["output"];
            if &doc["version"] != version
                || !doc["waiting"].as_array()?.is_empty()
                || !doc["skipped"].as_array()?.is_empty()
            {
                return None;
            }
            Some((
                doc["text"].as_str()?.to_owned(),
                doc["next_offset"].is_null(),
            ))
        }
        "turn" => {
            let room = hook.room.as_deref()?;
            let mut turns = hook.whole_turns(room, &[json!(id)]).ok()?;
            let turn = turns.pop()?;
            if turn["turn"] != id
                || turn["end"] != "Complete"
                || &turn["row"]["at"] != version
                || !shown_whole(&turn)
            {
                return None;
            }
            let text = scored_text(&turn);
            (!text.is_empty()).then_some((text, true))
        }
        _ => None,
    }
}

pub(super) fn complete(
    hook: &Hook,
    open: &Value,
    session: Option<&str>,
    spoken: &str,
    wrote: &str,
) {
    let Some(folder) = hook.folder.as_deref() else {
        return;
    };
    let scope = json!({"place":hook.place,"room":hook.room,"table":hook.table,"person":open["row"]["author"],"session":session});
    let visible = |unit: &Value| {
        body(
            hook,
            &text_of(&unit["kind"]),
            &text_of(&unit["id"]),
            &unit["version"],
            0,
        )
        .is_some()
    };
    if let Err(e) = join(folder, &scope, open, spoken, wrote, visible) {
        eprintln!("oneiron hook: local outcome not kept: {e}");
    }
}

fn path(folder: &Path, dir: &str, turn: &str) -> io::Result<PathBuf> {
    if turn.is_empty() || !turn.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(folder.join(dir).join(format!("{turn}.json")))
}

fn load(file: &Path) -> io::Result<Option<Value>> {
    match fs::read(file) {
        Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Called only after confirmed Complete of this opening. `wrote` comes
/// from wrote_since's session filter, never from text supplied by the user.
pub fn join(
    folder: &Path,
    scope: &Value,
    open: &Value,
    spoken: &str,
    wrote: &str,
    visible: impl Fn(&Value) -> bool,
) -> io::Result<()> {
    let Some(turn) = open["turn"].as_str() else {
        return Ok(());
    };
    if scope["person"].is_null()
        || open["row"]["author"] != scope["person"]
        || open["end"] != "Incomplete"
    {
        return Ok(());
    }
    let receipt = path(folder, "start-receipts", turn)?;
    let Some(r) = load(&receipt)? else {
        return Ok(());
    };
    if r["turn"] != turn
        || r["scope"] != *scope
        || r["session"] != scope["session"]
        || !matches!(r["judge"].as_str(), Some("shadow" | "trial"))
    {
        return Ok(());
    }
    let target = path(folder, "start-outcomes", turn)?;
    let guard = fs::File::open(&receipt)?;
    guard.lock()?;
    if target.exists() {
        return Ok(());
    }
    let mut units = Vec::new();
    for trace in r["judgments"].as_array().into_iter().flatten() {
        let Some(id) = trace["id"].as_str() else {
            continue;
        };
        if id.is_empty() || trace["version"].is_null() || !visible(trace) {
            continue;
        }
        let cited = spoken
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|s| s == id);
        let expanded = trace["read"]
            .as_str()
            .is_some_and(|call| !call.is_empty() && spoken.contains(call));
        let written = trace["kind"] == "note"
            && wrote.trim_start().strip_prefix(WROTE).is_some_and(|list| {
                list.split(", ")
                    .any(|entry| entry.split_whitespace().nth(1) == Some(id))
            });
        units.push(json!({"trace":trace,"weak":{"cited":cited,"expanded":expanded,"wrote":written},"strong":null,"revision":0}));
    }
    if units.is_empty() {
        return Ok(());
    }
    let data =
        json!({"turn":turn,"at":open["row"]["at"],"scope":scope,"epoch":r["epoch"],"units":units});
    frame::replace(&target, &serde_json::to_vec(&data)?)
}

/// A blind reviewer gets references, not the predictions, display status,
/// leads, or earlier labels. A fresh seed draws another order.
pub fn sample(
    folder: &Path,
    scope: &Value,
    turn: &str,
    seed: &str,
    visible: impl Fn(&Value) -> bool,
) -> io::Result<Vec<Value>> {
    let mut items = Vec::new();
    for unit in authorized(folder, scope, turn, visible)? {
        let t = &unit["trace"];
        items.push(json!({"turn":turn,"kind":t["kind"],"id":t["id"],"version":t["version"],"read":t["read"]}));
    }
    items.sort_by_cached_key(|item| frame::digest(json!([seed, item]).to_string().as_bytes()));
    Ok(items)
}

/// The local adjudicator supplies these separately, never via Talk or by
/// interpreting silence, discarded answers or a bundle keep as a negative.
#[derive(Serialize, Deserialize)]
pub struct Label {
    pub bears: bool,
    pub sufficient: usize,
    pub essential: bool,
    pub weight_permille: u16,
    pub fact: String,
    pub answer_id: String,
}

/// None deletes the label, retaining only the supersession watermark.
pub fn correct(
    folder: &Path,
    scope: &Value,
    item: &Value,
    revision: u64,
    label: Option<Label>,
    visible: impl Fn(&Value) -> bool,
) -> io::Result<bool> {
    let Some(turn) = item["turn"].as_str() else {
        return Ok(false);
    };
    let target = path(folder, "start-outcomes", turn)?;
    let guard = fs::File::open(path(folder, "start-receipts", turn)?)?;
    guard.lock()?;
    let Some(mut record) = load(&target)? else {
        return Ok(false);
    };
    if record["scope"] != *scope || record["turn"] != turn {
        return Ok(false);
    }
    for unit in record["units"].as_array_mut().into_iter().flatten() {
        let t = &unit["trace"];
        if ["kind", "id", "version"].iter().any(|&k| t[k] != item[k])
            || unit["revision"].as_u64().is_none_or(|r| r >= revision)
        {
            continue;
        }
        if let Some(l) = &label
            && (l.sufficient >= TIERS.len()
                || l.fact.is_empty()
                || l.answer_id.is_empty()
                || l.weight_permille == 0
                || !visible(t))
        {
            return Ok(false);
        }
        unit["revision"] = json!(revision);
        unit["strong"] = json!(label);
        frame::replace(&target, &serde_json::to_vec(&record)?)?;
        return Ok(true);
    }
    Ok(false)
}

/// Recheck authority at sampling and again at fit time, even for a label
/// which was valid when made. A local file is not a grant.
pub fn authorized(
    folder: &Path,
    scope: &Value,
    turn: &str,
    visible: impl Fn(&Value) -> bool,
) -> io::Result<Vec<Value>> {
    let Some(record) = load(&path(folder, "start-outcomes", turn)?)? else {
        return Ok(vec![]);
    };
    if record["scope"] != *scope || record["turn"] != turn {
        return Ok(vec![]);
    }
    Ok(record["units"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|u| visible(&u["trace"]))
        .map(|u| {
            let mut row = u.clone();
            row["at"] = record["at"].clone();
            row["turn"] = json!(turn);
            row["session"] = scope["session"].clone();
            row
        })
        .collect())
}
