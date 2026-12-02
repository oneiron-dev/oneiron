//! The idle rule's rows: `fold.idle.note` keeps one wait row per parked run and arms ONE deadline for it,
//! `fold.idle.lead_ms` before the provider's cache of its prefix ends; a run that comes back first drops it (old
//! `idle_fold/tables.rs`: one due row for each parked run, dropped when the run comes back). `fold.idle.check` is the
//! armed job. A wait row holds ids, classes and times, no word of content.

use super::ledger_rows::{new_key, prefix};
use super::{Call, output, unreadable};
use crate::forms::{IdleChecked, IdleNoteArgs, IdleNoted};
use crate::idle_rule::{CALL_BEFORE_EXPIRY_MS, SessionKind, WaitClass, WaitRecord, idle_call_due_ms};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{Answer, armed_about};
use serde::{Deserialize, Serialize};

/// One parked wait of a run (`fold.wait`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WaitRow {
    pub run: Id,
    pub wait: WaitRecord,
    pub cache_expires_ms: u64,
}

fn lead_ms(call: &Call<'_>) -> u64 {
    match call.cx.settings.get(&keys::IDLE_LEAD_MS) {
        Some(Value::Int(ms)) => u64::try_from(*ms).unwrap_or(0),
        _ => CALL_BEFORE_EXPIRY_MS,
    }
}

/// The run's open wait at the call's place, if one stands.
fn open_wait(call: &Call<'_>, run: Id) -> Option<(RowKey, WaitRow)> {
    call.view
        .scan(&kinds::WAIT, &prefix(run))
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::WAIT && row.place.is_inside(&call.cx.place))
        .filter_map(|(key, row)| row.read_in_form::<WaitRow>().ok().map(|wait| (RowKey::new(kinds::WAIT, key), wait)))
        .find(|(_, wait)| wait.run == run && wait.wait.is_open())
}

fn put(call: &Call<'_>, key: &RowKey, wait: &WaitRow) -> Result<Batch, Refusal> {
    Ok(Batch::new().put(Draft::in_form(key.clone(), kinds::WAIT, call.cx.place, wait).map_err(|_| unreadable("the wait's row"))?))
}

/// `fold.idle.note`: the loop's note that a run parked (a wait row and its one deadline; a second park while one is
/// open moves the deadline) or came back (the wait gets its return and the deadline is dropped).
pub(crate) fn note(call: &Call<'_>, args: IdleNoteArgs) -> Result<Answer, Refusal> {
    let open = open_wait(call, args.run);
    if !args.parked {
        let Some((key, mut wait)) = open else { return Ok(Answer { output: output(&IdleNoted { armed_for_ms: None }), ..Answer::default() }) };
        wait.wait.returned_at_ms = Some(call.cx.at.0);
        return Ok(Answer { output: output(&IdleNoted { armed_for_ms: None }), batch: put(call, &key, &wait)?, ..Answer::default() }.disarming(verbs::IDLE_CHECK, key));
    }
    let class = match args.class.as_str() {
        "user" => WaitClass::User,
        "tool" => WaitClass::Tool,
        _ => return Err(Refusal::new(words::INPUT_UNREADABLE, "a wait's class is `user` or `tool`")),
    };
    let kind = match args.session.as_str() {
        "connected" => SessionKind::Connected,
        "hosted" => SessionKind::Hosted,
        _ => SessionKind::Unknown,
    };
    let (key, wait) = match open {
        Some((key, wait)) => (key, WaitRow { cache_expires_ms: args.cache_expires_ms, ..wait }),
        None => (new_key(kinds::WAIT, args.run, call.cx.act), WaitRow { run: args.run, wait: WaitRecord { kind, class, parked_at_ms: call.cx.at.0, returned_at_ms: None, never: false }, cache_expires_ms: args.cache_expires_ms }),
    };
    let due = idle_call_due_ms(args.cache_expires_ms, lead_ms(call)).max(call.cx.at.0);
    let batch = put(call, &key, &wait)?;
    Ok(Answer { output: output(&IdleNoted { armed_for_ms: Some(due) }), batch, ..Answer::default() }.arming(verbs::IDLE_CHECK, key, Moment(due)))
}

/// `fold.idle.check`, the armed job: the idle call for one wait. Fold needs the catalogue's cache prices and the
/// prefix's size at the horizon (model-routing's), and Keep a 1-token refresh (a paid call, MW-1): neither is read
/// here yet, so by the ported rule a wait with no prices is Expire, and the cache is let go. It writes nothing.
pub(crate) fn check(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let key = armed_about(input)?;
    let open = call.view.get(&key).and_then(|row| row.read_in_form::<WaitRow>().ok()).is_some_and(|wait| wait.wait.is_open());
    let choice = if open { "expire" } else { "none" };
    Ok(Answer { output: output(&IdleChecked { choice: choice.into() }), ..Answer::default() })
}
