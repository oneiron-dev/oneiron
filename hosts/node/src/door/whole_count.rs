//! The door's `whole_count`: the rows of every table counted and digested by one walk over the store
//! ([`Snapshot::whole_count`], row the-store-tells-each-tables-whole-count-and-digest-when-asked).
//!
//! The walk reads every page once, so its time grows with the vault. It runs on the thread of the connection that asked
//! for it: the host's loop lends it a moment of the store, as short a work as any line's, and answers the other lines
//! meanwhile.

use super::{Asked, Reply, Request, Side, Talks, What, error, log_line, refused, result};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_store::{Snapshot, View, WholeCount};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{TryLockError, mpsc};
use std::time::Instant;

/// A method of its own and no argument of `status`: a host that knows no whole count refuses this name, where it would
/// pass an argument over and say nothing of it.
pub(super) const METHOD: &str = "whole_count";

/// Another count runs. Each walk holds pages up to the store's number for them, so there is one at a time.
const RUNNING: Name = Name::new("host.whole_count_running");

/// The host stopped before the walk was over: nothing of it is told.
const CUT_SHORT: Name = Name::new("host.whole_count_cut_short");

fn cut_short() -> Refusal {
    let why = "the host stops, and the count was not over: ask the host that comes after it";
    Refusal::new(CUT_SHORT, why)
}

/// The answer to a `whole_count`, made on the thread of its connection; `None` for every other line.
pub(super) fn here(
    line: &str,
    side: Side,
    talks: &Talks,
    send: &mpsc::Sender<Asked>,
    waiting: &AtomicBool,
) -> Option<String> {
    if !line.contains(METHOD) {
        return None;
    }
    let request: Request = serde_json::from_str(line).ok()?;
    if request.method.as_deref() != Some(METHOD) {
        return None;
    }
    let id = request.id.unwrap_or(Value::Null);
    Some(match count(side, talks, || moment(send, waiting)) {
        Ok(told) => result(id, told),
        Err(refusal) => {
            let (code, message, data) = refused(refusal);
            error(id, code, &message, data)
        }
    })
}

/// A moment of the store, lent by the host's loop between two lines.
fn moment(send: &mpsc::Sender<Asked>, waiting: &AtomicBool) -> Result<Snapshot, Refusal> {
    let (reply, lent) = mpsc::channel();
    // A loop that is over drops what it was asked, and with it the way of the answer.
    let _ = send.send(Asked {
        what: What::Moment(reply),
        reply: Reply::None,
        came: Instant::now(),
        steps: None,
        items: Vec::new(),
    });
    waiting.store(true, Ordering::SeqCst);
    lent.recv().unwrap_or_else(|_| Err(cut_short()))
}

fn count(
    side: Side,
    talks: &Talks,
    moment: impl Fn() -> Result<Snapshot, Refusal>,
) -> Result<Value, Refusal> {
    let _one_at_a_time = match talks.counting.try_lock() {
        Ok(one) => one,
        Err(TryLockError::Poisoned(one)) => one.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let why = "another whole count runs at this door: ask again once it is told";
            return Err(Refusal::new(RUNNING, why));
        }
    };
    let began = Instant::now();
    let go_on = || !talks.stopped.load(Ordering::SeqCst);
    let counted = moment()?.whole_count(&go_on).ok_or_else(cut_short)?;
    let took = began.elapsed();
    let commit_at_end = moment()?.seq();
    let tables = || counted.tables.values().flatten();
    log_line(format!(
        "host.whole_count: commit={} tables={} not_counted={} rows={} ms={}",
        counted.commit,
        tables().count(),
        counted.tables.len() - tables().count(),
        tables().map(|table| table.rows).sum::<u64>(),
        took.as_millis()
    ));
    Ok(told(&counted, commit_at_end, side))
}

/// What `side` is told of a count.
fn told(counted: &WholeCount, commit_at_end: u64, side: Side) -> Value {
    let said = |why: &Refusal| json!({"word": why.word.as_str(), "why": why.why});
    let tables = counted.tables.iter().map(|(table, count)| {
        let mut told = json!({"table": table.as_str()});
        match count {
            Ok(count) => {
                told["rows"] = count.rows.into();
                told["stay"] = count.stay.into();
                // The digest of a small table would confirm a guess of a row that the asker may not read.
                if side == Side::Owners {
                    told["digest"] = hex::encode(&count.digest).into();
                }
            }
            Err(why) => told["not_counted"] = said(why),
        }
        told
    });
    let made_again = counted.made_again.iter().map(|(table, rows)| match rows {
        Ok(rows) => json!({"table": table.as_str(), "rows": rows}),
        Err(why) => json!({"table": table.as_str(), "not_counted": said(why)}),
    });
    let unread = counted.unread.iter().map(|tables| {
        let end = |table: &Option<Name>| table.as_ref().map(|table| table.as_str().to_string());
        json!({"from": end(&tables.from), "to": end(&tables.to), "not_counted": said(&tables.why)})
    });
    json!({
        "commit": counted.commit,
        "commit_at_end": commit_at_end,
        "whole": counted.is_whole(),
        "tables": tables.collect::<Vec<_>>(),
        "made_again": made_again.collect::<Vec<_>>(),
        "unread": unread.collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_store::Store;

    /// The word a count is refused with at a door whose loop lends the moments of an empty store.
    fn refused_with(talks: &Talks) -> String {
        let (store, _writer) = Store::open_in_memory();
        let refusal = count(Side::Owners, talks, || Ok(store.snapshot())).unwrap_err();
        refusal.word.as_str().to_string()
    }

    #[test]
    fn a_whole_count_is_refused_while_another_one_runs() {
        let talks = Talks::default();
        let _the_other = talks.counting.lock().unwrap();
        assert_eq!(refused_with(&talks), "host.whole_count_running");
    }

    #[test]
    fn a_whole_count_that_the_hosts_stop_cuts_short_tells_no_number() {
        let talks = Talks::default();
        talks.stopped.store(true, Ordering::SeqCst);
        assert_eq!(refused_with(&talks), "host.whole_count_cut_short");
        // Nor does one that the loop no longer takes up.
        let (send, asked) = mpsc::channel();
        drop(asked);
        let line = json!({"id": 7, "method": METHOD}).to_string();
        let waiting = AtomicBool::new(false);
        let answer = here(&line, Side::Owners, &Talks::default(), &send, &waiting);
        let answer: Value = serde_json::from_str(&answer.expect("it is answered here")).unwrap();
        assert_eq!(
            answer["error"]["data"]["word"],
            "host.whole_count_cut_short"
        );
        assert_eq!(answer["id"], 7);
    }
}
