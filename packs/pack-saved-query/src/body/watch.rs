//! The watch: the smallest standing question, one row and the test "it changed". PORT of old
//! `crates/oneiron/src/saved_query/memory_watch.rs` (342): one watch for each (watcher, row), so a second set is the
//! same row (its id is deterministic); no count refuses a watch (FIX 8186); an agent keeps watches of its own and
//! reads them by asking (CHOICE[SQ-4]: the old key that kept agents out is not carried, nothing is pushed). A watch
//! names its row as its source: the reader rule shows it only to a reader of that row, and an erase of the row
//! takes it.

use super::{Act, done, unreadable};
use crate::forms::{Watch, WatchArgs};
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
    /// Set (`on`) or clear a watch on a row the reader is shown, inside the call's place.
    pub(crate) fn set_watch(&self, args: WatchArgs, on: bool) -> Result<Answer, Refusal> {
        let stands = self.view.get(&args.row).filter(|row| row.place.is_inside(&self.cx.place)).ok_or_else(unreadable)?;
        let watch = Watch { watcher: self.cx.for_whom.id, row: args.row.clone(), on, seen_at: stands.stamp.when.0, changed: false };
        let key = watch_key(watch.watcher, &args.row);
        // A put over the watch already there is taken only where this act's view gave it.
        let _shown = self.view.get(&key);
        let draft = Draft::in_form(key, kinds::WATCH, self.cx.place, &watch).map_err(|_| unreadable())?;
        let batch = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::WATCH), &self.writer(), draft, &[args.row])?;
        done(&watch, batch)
    }

    /// The caller's watches that are on, each with "it changed" since it was set; a row the reader is no longer
    /// shown takes its watch out of the answer with it.
    pub(crate) fn watches(&self) -> Result<Answer, Refusal> {
        let watches: Vec<Watch> = self
            .view
            .scan(&kinds::WATCH, &self.cx.for_whom.id.to_stored())
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<Watch>().ok())
            .filter(|watch| watch.on)
            .map(|watch| Watch { changed: self.view.get(&watch.row).is_some_and(|row| row.stamp.when.0 > watch.seen_at), ..watch })
            .collect();
        done(&watches, Batch::new())
    }
}
