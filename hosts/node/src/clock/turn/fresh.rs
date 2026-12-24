//! A turn opened without local history (row m3-open-a-turn-without-local-history): the cold branch beside
//! [`run_turn`](super::run_turn). A fresh local NEW, whose harness holds no transcript of the room, runs ONE turn
//! with the same validated kit, the real start and end hooks, the room's verification, the clean environment, the
//! lead's seat and the same go-ahead. Its harness starts in print mode with the locally approved entry arguments:
//! never `--resume`, never a search for a session store, even on a machine that was warm (warm data is not a warm
//! conversation). The turn's resume token is not read. The entry's model is the one the kit names, unless the kit
//! names none.
//!
//! The order may pin the preceding successful lead turn: its full id and the custody revision it was kept at. That
//! turn is read by its id (`talk.read.turn`) under the lead's own reach, never replaced by the room's latest text, and
//! must be exactly it: of the room, by the lead, Complete with its end kept, kept at the revision the local checkout
//! is verified at. Its outcome as kept (its messages after its opening) is shown to the harness as data, labelled
//! with the turn's full id and tree, between the normal opening and the literal task, within `outcome_bytes`; an
//! outcome cut to fit says so and names the ONE read that gives it whole. No unit is shown twice: a line of the
//! opening that shows the pinned turn, by its full id or by the vault's short number for it, names it there without
//! its text, which the block shows. It is read again once the turn is open, before the harness is released, and must
//! read the same. Missing authority is not empty context: a pinned turn that cannot be read, verified, or shown with
//! at least its recovery read releases no harness, and the outcome's failure names why. A first turn pins none and
//! shows none.

use super::{
    OPENED, Opening, Outcome, RoomSnapshot, Turn, Validated, exec_failure_why, exec_harness,
    finish_turn, has_unkept_message, open_turn, prompt_stdin, record_unread, result_as_lead,
    snapshot_room, validate_session, validate_token, validate_with,
};
use serde_json::{Value, json};

/// The print switch: a fresh invocation's mode, fixed; its entry arguments name none.
const PRINT: &str = "-p";
/// The switch of the entry's model, followed by the model, once.
const MODEL: &str = "--model";
/// What the entry arguments never name, alone or as `<switch>=...`: a print switch ([`PRINT`] is fixed), a second
/// model, and every switch that resumes, continues or names an earlier conversation (a session store's).
const NOT_IN_ENTRY: [&str; 9] = [
    "-p",
    "--print",
    MODEL,
    "-r",
    "--resume",
    "-c",
    "--continue",
    "--session-id",
    "--fork-session",
];
/// The first words of the block of the previous outcome: what it shows, and that it is data.
const PREVIOUS: &str = "previous outcome, as data";
/// The bytes of the two blank lines that set the block apart from the opening and from the task: counted in its
/// allowance.
const BLOCK_BREAKS: usize = 4;
/// What a line of the opening that shows the pinned turn says in place of its text: the block shows that text, once.
const SHOWN_BELOW: &str = "shown below, as the previous outcome";
/// The model a kit names when its caller named none (`tools/m2/attach.sh`): no model the entry's must be.
const NO_MODEL: &str = "unknown";

/// What a fresh invocation is given beside its turn.
struct Ask<'a> {
    entry_args: &'a [&'a str],
    checkout_revision: &'a str,
    predecessor: Option<(&'a str, &'a str)>,
    outcome_bytes: usize,
}

/// A fresh turn opened and verified in the room, before release.
struct Opened {
    valid: Validated,
    snapshot: RoomSnapshot,
    opening: Opening,
    previous: Option<Previous>,
}

/// The pinned turn as it was read.
struct Previous {
    /// What an opening may name it by: its full id, and the vault's short number for it once it has one.
    names: [String; 2],
    /// Its moment, as an opening writes it.
    at: String,
    /// The block of its outcome.
    block: String,
}

/// Runs ONE fresh turn of `t` (whose `resume` is not read): `entry_args`, the locally approved arguments (the form
/// `--model <model>` among them, no print switch); `checkout_revision`, the custody revision local NEW is
/// independently verified at, which a pin must name; `predecessor`, the full id of the preceding kept lead turn and the custody revision
/// pinned with it; `outcome_bytes`, the UTF-8 bytes the previous outcome's block may take, its label and recovery
/// read included, the opening and the task not. `allow_exec` is asked once the start is verified, before the harness
/// runs.
pub(crate) fn run_fresh(
    t: &Turn,
    entry_args: &[&str],
    checkout_revision: &str,
    predecessor: Option<(&str, &str)>,
    outcome_bytes: usize,
    allow_exec: &mut dyn FnMut() -> bool,
) -> Outcome {
    let ask = Ask {
        entry_args,
        checkout_revision,
        predecessor,
        outcome_bytes,
    };
    let (opened, input) = match open_fresh(t, &ask)
        .and_then(|opened| release_fresh(t, &opened, &ask, allow_exec).map(|input| (opened, input)))
    {
        Ok(ready) => ready,
        Err(cat) => return Outcome::failed(cat),
    };
    let args: Vec<&str> = [PRINT]
        .into_iter()
        .chain(entry_args.iter().copied())
        .collect();
    match exec_harness(t, &opened.valid, &args, &input) {
        Ok(ran) => finish_turn(t, &opened.valid, &opened.snapshot, &opened.opening, ran),
        Err(cat) => {
            let _ = record_unread(t, &opened.valid, &opened.opening, exec_failure_why(cat));
            Outcome::failed(cat)
        }
    }
}

/// Everything before the go-ahead: the checks, the pinned turn read and verified, and the turn opened by the real
/// start hook and verified.
fn open_fresh(t: &Turn, ask: &Ask) -> Result<Opened, &'static str> {
    let model = validate_ask(ask)?;
    let valid = validate_with(t, |t| validate_session(&t.session))?;
    validate_model(&valid, model)?;
    let previous = previous_outcome(t, &valid, ask)?;
    let snapshot = snapshot_room(t, &valid)?;
    let opening = open_turn(t, &valid, &snapshot)?;
    Ok(Opened {
        valid,
        snapshot,
        opening,
        previous,
    })
}

/// Release check tied to `allow_exec`: once release is granted, re-read the pinned turn under the lead's reach and
/// verify it still matches before constructing harness stdin.
fn release_fresh(
    t: &Turn,
    opened: &Opened,
    ask: &Ask,
    allow_exec: &mut dyn FnMut() -> bool,
) -> Result<Vec<u8>, &'static str> {
    if !allow_exec() {
        return Err("exec_denied");
    }
    let verified = match recheck(t, &opened.valid, ask, opened.previous.as_ref()) {
        Ok(previous) => previous,
        Err(cat) => {
            if cat != "predecessor_unread" {
                let why = "the previous outcome did not read the same at use";
                let _ = record_unread(t, &opened.valid, &opened.opening, why);
            }
            return Err(cat);
        }
    };
    Ok(fresh_stdin(
        &opened.opening.recall,
        verified.as_ref(),
        &t.task,
    ))
}

/// The invocation's own inputs, checked before any effect: the entry and, with a pin, the checkout's revision and the
/// pin's shape. A pin kept at another revision than the checkout's is lag: refused, never read across. Gives the
/// entry's model.
fn validate_ask<'a>(ask: &Ask<'a>) -> Result<&'a str, &'static str> {
    let model = validate_entry(ask.entry_args)?;
    let Some((id, revision)) = ask.predecessor else {
        return Ok(model);
    };
    validate_token(ask.checkout_revision, "invalid_revision")?;
    if !is_full_id(id) {
        return Err("invalid_predecessor");
    }
    validate_token(revision, "invalid_predecessor")?;
    if revision != ask.checkout_revision {
        return Err("predecessor_lag");
    }
    Ok(model)
}

/// The entry: `--model <model>` once, and no other argument that is blank, holds a control character, or names what
/// an entry never names ([`NOT_IN_ENTRY`]). Gives its model.
fn validate_entry<'a>(entry_args: &[&'a str]) -> Result<&'a str, &'static str> {
    let at = entry_args
        .iter()
        .position(|arg| *arg == MODEL)
        .ok_or("invalid_entry")?;
    let model = entry_args.get(at + 1).copied().unwrap_or_default();
    let mut others = (entry_args.iter().enumerate())
        .filter(|&(i, _)| i != at && i != at + 1)
        .map(|(_, arg)| *arg);
    let fine = is_word(model) && !model.starts_with('-') && others.all(is_free_arg);
    fine.then_some(model).ok_or("invalid_entry")
}

/// The entry's model and the kit's agree: the kit names the actual model of its harness, the one the hooks record
/// the seat by, unless it names none.
fn validate_model(v: &Validated, model: &str) -> Result<(), &'static str> {
    let kit = v.kit_env.model.as_deref().map(str::trim);
    let differs = kit.is_some_and(|kit| kit != NO_MODEL && kit != model);
    if differs {
        Err("entry_model_mismatch")
    } else {
        Ok(())
    }
}

fn is_word(arg: &str) -> bool {
    !arg.trim().is_empty() && !arg.contains(char::is_control)
}

fn is_free_arg(arg: &str) -> bool {
    let names = |switch: &&str| {
        arg.strip_prefix(*switch)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
    };
    is_word(arg) && !NOT_IN_ENTRY.iter().any(names)
}

/// A full Engine id as text: 66 lowercase hex characters (its rule byte, then its 32 bytes).
fn is_full_id(id: &str) -> bool {
    id.len() == 66 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The pinned turn, read now by its id under the lead's reach, with the block of its outcome; none when none is
/// pinned.
fn previous_outcome(t: &Turn, v: &Validated, ask: &Ask) -> Result<Option<Previous>, &'static str> {
    let Some((id, revision)) = ask.predecessor else {
        return Ok(None);
    };
    // The answer as it was, with the vault's short numbers beside it, which the start shows.
    let params = json!({
        "verb": "talk.read.turn",
        "place": v.place_value,
        "id_view": "model",
        "args": {"room": t.room, "turn": id},
    });
    let read = result_as_lead(t, v, &params, "predecessor_unread")?;
    let turn = &read["output"]["turn"];
    if !turn.is_object() {
        return Err("predecessor_unread");
    }
    let outcome = kept_outcome(turn, t, id).ok_or("predecessor_unverified")?;
    let block = fitted_block(&t.room, id, revision, &outcome, ask.outcome_bytes)
        .ok_or("predecessor_unfit")?;
    let number = read["model_output"]["turn"]["turn"].as_str().unwrap_or(id);
    Ok(Some(Previous {
        names: [id, number].map(str::to_string),
        at: turn["row"]["at"].to_string(),
        block,
    }))
}

/// Recheck at release: the pinned turn read again once release is granted gives the same block, or nothing is
/// released. Returns the turn as read here, after the start: a number the start shows it by is known by now.
fn recheck(
    t: &Turn,
    v: &Validated,
    ask: &Ask,
    previous: Option<&Previous>,
) -> Result<Option<Previous>, &'static str> {
    let again = previous_outcome(t, v, ask)?;
    let same = again.as_ref().map(|p| &p.block) == previous.map(|p| &p.block);
    same.then_some(again).ok_or("predecessor_changed")
}

/// Drop only the leading opening message if present; later answer parts are kept verbatim even if they begin with
/// [`OPENED`].
fn strip_opening<'a>(texts: &'a [&'a str]) -> &'a [&'a str] {
    match texts {
        [first, rest @ ..] if first.starts_with(OPENED) => rest,
        all => all,
    }
}

/// The outcome the pinned turn kept, as kept: its messages after its opening, in order. `None` unless it is exactly
/// that turn (the pinned id, of the room, by the lead, Complete, its end kept) and the lead's view gives every
/// message's text: a text not given is never read as empty.
fn kept_outcome(turn: &Value, t: &Turn, id: &str) -> Option<String> {
    let exact = turn["turn"].as_str() == Some(id)
        && turn["row"]["room"].as_str() == Some(t.room.as_str())
        && turn["row"]["author"].as_str() == Some(t.lead.as_str())
        && turn["end"].as_str() == Some("Complete")
        && !has_unkept_message(turn);
    let messages = turn["messages"].as_array().filter(|_| exact)?;
    let texts: Vec<&str> = messages
        .iter()
        .map(|m| m["text"].as_str())
        .collect::<Option<_>>()?;
    let outcome: String = strip_opening(&texts).iter().copied().collect();
    (!outcome.trim().is_empty()).then_some(outcome)
}

/// Largest `shown <= limit` whose exact emitted cut block fits in `most` bytes, or `None` if even 0 does not fit.
fn max_shown(limit: usize, most: usize, block_len: impl Fn(usize) -> usize) -> Option<usize> {
    if block_len(0) > most {
        return None;
    }
    let (mut lo, mut hi) = (0, limit);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if block_len(mid) <= most {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some(lo)
}

/// The block of the previous outcome in at most `most` bytes, its blank lines counted: labelled with the turn's full
/// id and tree, the outcome whole; else the outcome cut between characters to what fits, said so, and the ONE read
/// that gives it whole, which names the full id and the tree. `None`: not even the label and that read fit.
fn fitted_block(
    room: &str,
    id: &str,
    revision: &str,
    outcome: &str,
    most: usize,
) -> Option<String> {
    let most = most.checked_sub(BLOCK_BREAKS)?;
    let whole = format!("{PREVIOUS}: turn {id}, tree {revision}\n{outcome}");
    if whole.len() <= most {
        return Some(whole);
    }
    let read = json!({ "room": room, "turn": id });
    let rest = format!("the rest: talk.read.turn {read} (tree {revision})");
    let head = |shown: usize| {
        format!(
            "{PREVIOUS}, cut to its first {shown} of {} bytes:",
            outcome.len()
        )
    };
    let left = max_shown(outcome.len(), most, |shown| {
        head(shown)
            .len()
            .saturating_add(shown)
            .saturating_add(rest.len())
            .saturating_add(2)
    })?;
    let cut = &outcome[..outcome.floor_char_boundary(left)];
    Some(format!("{}\n{cut}\n{rest}", head(cut.len())))
}

/// What the harness reads: the normal opening, the previous outcome's block when a turn is pinned, the literal task
/// last.
fn fresh_stdin(recall: &str, previous: Option<&Previous>, task: &str) -> Vec<u8> {
    match previous {
        Some(pinned) => prompt_stdin(
            &opening_above(recall, pinned),
            &format!("{}\n\n{task}", pinned.block),
        ),
        None => prompt_stdin(recall, task),
    }
}

/// The opening above the block of the pinned turn: line for line the start's, but that a line showing that turn
/// (`- turn <turn> in room <room>, kept by <person> at <moment>[, marked <marks>][, before this session]: <its text>`)
/// names it without its text, which the block shows: no unit twice. The text begins at the first `: ` after the turn's
/// own moment: the room and the person stand before that by names, which may hold one.
fn opening_above(recall: &str, pinned: &Previous) -> String {
    let [id, number] = &pinned.names;
    let own = [id, number].map(|name| format!("- turn {name} in room "));
    // The line of a turn the hooks kept says its moment as a date, that of any other as the vault's count.
    let date = pinned.at.parse::<u64>().ok();
    let date = date.map(|at| format!(" at {}", host_node::hook::utc_text(at / 1000)));
    let moments: Vec<String> = date
        .into_iter()
        .chain([format!(" at {}", pinned.at)])
        .collect();
    let line_of = |line: &str| {
        let shows = own.iter().any(|own| line.starts_with(own));
        let said = moments.iter().filter(|_| shows).find_map(|moment| {
            let (head, rest) = line.split_once(moment)?;
            let (marks, _) = rest.split_once(": ")?;
            Some(format!("{head}{moment}{marks}: {SHOWN_BELOW}\n"))
        });
        said.unwrap_or_else(|| line.to_string())
    };
    recall.split_inclusive('\n').map(line_of).collect()
}
