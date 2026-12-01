//! The watch: the smallest standing question, one row and the test "it changed". PORT of old
//! `crates/oneiron/src/saved_query/memory_watch.rs` (342): one watch for each (watcher, row), so a second set is the
//! same row (its id is deterministic); no count refuses a watch (FIX 8186); an agent keeps watches of its own and
//! reads them by asking (CHOICE[SQ-4]: the old key that kept agents out is not carried, nothing is pushed). A watch
//! names its row as its source: the reader rule shows it only to a reader of that row, and an erase of the row
//! takes it.

use super::{Act, done, unreadable};
use crate::forms::{Watch, WatchArgs, WatchListArgs};
use crate::kinds;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, RowKey};

/// `<watcher id>/<the row's table>\0<the row's key>`.
fn watch_key(watcher: core_pack_api::base::fingerprint::Id, row: &RowKey) -> RowKey {
    let part = [row.table.as_str().as_bytes(), &[0], row.key.as_slice()].concat();
    RowKey::new(kinds::WATCH, [watcher.to_stored().as_slice(), b"/", part.as_slice()].concat())
}

impl Act<'_> {
    /// Set (`on`) or clear a watch on a row the reader is shown, inside the call's place. A watch that is on and is
    /// set again stands as it is: "it changed" is not lost by setting twice. A clear keeps the version the watch
    /// saw; a set after a clear watches from the row as it stands then. A rewrite keeps the watch's own place.
    pub(crate) fn set_watch(&self, args: WatchArgs, on: bool) -> Result<Answer, Refusal> {
        let stands = self.view.get(&args.row).filter(|row| row.place.is_inside(&self.cx.place)).ok_or_else(unreadable)?;
        let key = watch_key(self.cx.for_whom.id, &args.row);
        let kept_row = self.view.get(&key);
        let kept = kept_row.as_ref().and_then(|row| row.read_in_form::<Watch>().ok());
        if let Some(kept) = kept.as_ref().filter(|kept| kept.on && on) {
            return done(kept, Batch::new());
        }
        let seen_version = if on { stands.version() } else { kept.map_or(stands.version(), |kept| kept.seen_version) };
        let watch = Watch { watcher: self.cx.for_whom.id, row: args.row.clone(), on, seen_version, changed: false };
        let place = kept_row.map_or(self.cx.place, |row| row.place);
        let draft = Draft::in_form(key, kinds::WATCH, place, &watch).map_err(|_| unreadable())?;
        let batch = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::WATCH), &self.writer(), draft, &[args.row])?;
        done(&watch, batch)
    }

    /// The caller's watches inside the call's place that are on, each with "it changed": the row stands at another
    /// version than the one the watch saw. A row the view no longer gives (deleted, or no longer shown) takes its
    /// watch out of the answer: a watch outlives a deleted row, since a delete keeps what was derived.
    pub(crate) fn watches(&self, _: WatchListArgs) -> Result<Answer, Refusal> {
        let watches: Vec<Watch> = self
            .view
            .scan(&kinds::WATCH, &self.cx.for_whom.id.to_stored())
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&self.cx.place))
            .filter_map(|(_, row)| row.read_in_form::<Watch>().ok())
            .filter(|watch| watch.on)
            .filter_map(|watch| self.view.get(&watch.row).map(|row| Watch { changed: row.version() != watch.seen_version, ..watch }))
            .collect();
        done(&watches, Batch::new())
    }
}
